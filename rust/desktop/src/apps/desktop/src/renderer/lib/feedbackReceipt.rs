//! Port of `apps/desktop/src/renderer/lib/feedbackReceipt.ts`.
#![allow(non_snake_case)]

use crate::packages::app_core::src::api::daemon::http::{Http, HttpCancellation};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/feedbackReceipt.ts";
pub const TS_LINES: usize = 165;

type Action = Arc<dyn Fn() + Send + Sync>;
type LoginErrorHandler = Arc<dyn Fn(&str, Option<&str>) -> bool + Send + Sync>;
type Dismiss = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedbackAttachment {
    Media { name: String, mime: String, bytes: Vec<u8> },
    Diagnostics,
    DiagnosticsFile { name: String, bytes: Vec<u8> },
    Session { session_id: String },
}

struct CancelState {
    aborted: AtomicBool,
    http: HttpCancellation,
    next: AtomicU64,
    listeners: Mutex<BTreeMap<u64, Action>>,
}

#[derive(Clone)]
pub struct CancelFlag(Arc<CancelState>);

impl Default for CancelFlag {
    fn default() -> Self { Self::new() }
}

impl CancelFlag {
    pub fn new() -> Self {
        Self(Arc::new(CancelState {
            aborted: AtomicBool::new(false), http: HttpCancellation::default(),
            next: AtomicU64::new(1), listeners: Mutex::new(BTreeMap::new()),
        }))
    }

    pub fn abort(&self) {
        if self.0.aborted.swap(true, Ordering::SeqCst) { return; }
        self.0.http.cancel();
        let listeners = std::mem::take(&mut *self.0.listeners.lock().unwrap_or_else(|error| error.into_inner()));
        for listener in listeners.into_values() { listener(); }
    }

    pub fn is_aborted(&self) -> bool { self.0.aborted.load(Ordering::SeqCst) }

    pub fn cancellation(&self) -> &HttpCancellation { &self.0.http }

    pub fn on_abort(&self, action: Action) -> CancelRegistration {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let mut listeners = self.0.listeners.lock().unwrap_or_else(|error| error.into_inner());
        if self.is_aborted() {
            drop(listeners);
            action();
        } else {
            listeners.insert(id, action);
        }
        CancelRegistration { source: Arc::downgrade(&self.0), id }
    }

    pub(crate) fn linked(&self, other: &Self) -> (Self, Vec<CancelRegistration>) {
        let combined = Self::new();
        let first = combined.clone();
        let second = combined.clone();
        let bindings = vec![self.on_abort(Arc::new(move || first.abort())), other.on_abort(Arc::new(move || second.abort()))];
        (combined, bindings)
    }
}

pub struct CancelRegistration { source: Weak<CancelState>, id: u64 }

impl Drop for CancelRegistration {
    fn drop(&mut self) {
        if let Some(source) = self.source.upgrade() {
            source.listeners.lock().unwrap_or_else(|error| error.into_inner()).remove(&self.id);
        }
    }
}

pub trait FeedbackToastHost: Send + Sync {
    fn next_toast_key(&self) -> u64;
    fn dismiss_toast_by_key(&self, key: u64) -> bool;
    fn toast(&self, options: Value, key: u64, cancel: CancelFlag);
    fn set_action(&self, key: u64, action: Action);
}

#[derive(Clone)]
struct NativeToast {
    key: u64,
    options: Value,
    cancel: CancelFlag,
    created: Instant,
    action: Option<Action>,
}

#[derive(Default)]
struct ToastState {
    next: AtomicU64,
    records: Mutex<VecDeque<NativeToast>>,
}

#[derive(Clone)]
pub struct DesktopFeedbackToastHost(Arc<ToastState>);

impl Default for DesktopFeedbackToastHost {
    fn default() -> Self {
        static STATE: OnceLock<Arc<ToastState>> = OnceLock::new();
        Self(STATE.get_or_init(|| Arc::new(ToastState::default())).clone())
    }
}

impl DesktopFeedbackToastHost {
    fn snapshot(&self) -> Vec<NativeToast> {
        let mut records = self.0.records.lock().unwrap_or_else(|error| error.into_inner());
        records.retain(|record| {
            let duration = record.options["duration"].as_u64().unwrap_or(6000);
            !record.cancel.is_aborted() && (duration == 0 || record.created.elapsed().as_millis() < duration as u128)
        });
        records.iter().cloned().collect()
    }
}

impl FeedbackToastHost for DesktopFeedbackToastHost {
    fn next_toast_key(&self) -> u64 { self.0.next.fetch_add(1, Ordering::Relaxed) + 1 }

    fn dismiss_toast_by_key(&self, key: u64) -> bool {
        let mut records = self.0.records.lock().unwrap_or_else(|error| error.into_inner());
        let previous = records.len();
        records.retain(|record| record.key != key);
        previous != records.len()
    }

    fn toast(&self, options: Value, key: u64, cancel: CancelFlag) {
        if cancel.is_aborted() { return; }
        let mut records = self.0.records.lock().unwrap_or_else(|error| error.into_inner());
        records.retain(|record| record.key != key && !record.cancel.is_aborted());
        while records.len() >= 16 { records.pop_front(); }
        records.push_back(NativeToast { key, options, cancel, created: Instant::now(), action: None });
    }

    fn set_action(&self, key: u64, action: Action) {
        if let Some(record) = self.0.records.lock().unwrap_or_else(|error| error.into_inner()).iter_mut().find(|record| record.key == key) {
            record.action = Some(action);
        }
    }
}

pub trait FeedbackApi: Send + Sync {
    fn upload_feedback_session(&self, feedback_id: i64, session_id: &str, host_id: Option<&str>, cancel: &CancelFlag) -> Result<i64, String>;
    fn upload_feedback_attachment(&self, feedback_id: i64, kind: &str, name: &str, mime: &str, bytes: &[u8], cancel: &CancelFlag) -> Result<i64, String>;
    fn collect_diagnostics(&self) -> Result<(String, Vec<u8>), String>;
}

#[derive(Clone)]
pub struct DesktopFeedbackApi {
    pub http: Http,
    pub route_host: Option<String>,
    pub diagnostics: crate::apps::desktop::src::renderer::lib::feedbackDiagnostics::DesktopFeedbackDiagnosticsBridge,
}

impl DesktopFeedbackApi {
    pub fn new(http: Http) -> Self { Self { http, route_host: None, diagnostics: Default::default() } }

    fn route(&self, path: &str) -> String {
        match &self.route_host {
            Some(host) => format!("/api/v1/hosts/{}/proxy{path}", crate::pathEncoding::url_escape_segment(host)),
            None => path.to_string(),
        }
    }

    fn upload_id(value: &Value) -> Result<i64, String> {
        value["upload_id"].as_i64().filter(|id| *id > 0).ok_or_else(|| "Invalid feedback attachment daemon response".to_string())
    }
}

impl FeedbackApi for DesktopFeedbackApi {
    fn upload_feedback_session(&self, feedback_id: i64, session_id: &str, host_id: Option<&str>, cancel: &CancelFlag) -> Result<i64, String> {
        let mut body = json!({ "session_id": session_id });
        if let Some(host) = host_id { body["host_id"] = json!(host); }
        let result = self.http.request_unbounded_cancellable("POST", &self.route(&format!("/api/v1/feedback/{feedback_id}/attachments/session")), Some(body), cancel.cancellation())?;
        cancel.cancellation().check()?;
        Self::upload_id(&result)
    }

    fn upload_feedback_attachment(&self, feedback_id: i64, kind: &str, name: &str, mime: &str, bytes: &[u8], cancel: &CancelFlag) -> Result<i64, String> {
        if kind != "media" && kind != "diagnostics" { return Err("Unsupported feedback attachment kind".to_string()); }
        if kind == "media" && !(mime.starts_with("image/") || mime.starts_with("video/")) { return Err("Unsupported feedback media attachment type".to_string()); }
        let result = self.http.request_multipart_cancellable(&self.route(&format!("/api/v1/feedback/{feedback_id}/attachments?kind={kind}")), "file", name, mime, bytes, cancel.cancellation())?;
        cancel.cancellation().check()?;
        Self::upload_id(&result)
    }

    fn collect_diagnostics(&self) -> Result<(String, Vec<u8>), String> {
        use crate::apps::desktop::src::renderer::lib::feedbackDiagnostics::FeedbackDiagnosticsBridge;
        self.diagnostics.collect_feedback_diagnostics()
    }
}

pub trait TranslatorLike: Send + Sync { fn t(&self, key: &str, params: Option<&Map<String, Value>>) -> String; }

pub struct DesktopFeedbackTranslator(pub crate::i18n::Locale);

impl TranslatorLike for DesktopFeedbackTranslator {
    fn t(&self, key: &str, params: Option<&Map<String, Value>>) -> String {
        let mut text = crate::i18n::t(self.0, key).to_string();
        if let Some(params) = params {
            for (name, value) in params { text = text.replace(&format!("{{{name}}}"), &value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())); }
        }
        text
    }
}

pub fn show_feedback_toast(host: Arc<dyn FeedbackToastHost>, options: Value, cancel: &CancelFlag) -> Dismiss {
    if cancel.is_aborted() { return Arc::new(|| false); }
    let key = host.next_toast_key();
    host.toast(options, key, cancel.clone());
    Arc::new(move || host.dismiss_toast_by_key(key))
}

pub fn show_feedback_error(host: Arc<dyn FeedbackToastHost>, t: &dyn TranslatorLike, message: &str, cancel: &CancelFlag) {
    show_feedback_toast(host, json!({ "variant": "danger", "title": t.t(message, None) }), cancel);
}

fn attachment_names(t: &dyn TranslatorLike, items: &[FeedbackAttachment]) -> String {
    items.iter().map(|item| match item {
        FeedbackAttachment::Media { name, .. } => name.clone(),
        FeedbackAttachment::Session { .. } => t.t("feedback.sessionFile", None),
        FeedbackAttachment::Diagnostics | FeedbackAttachment::DiagnosticsFile { .. } => t.t("feedback.diagnosticsFile", None),
    }).collect::<Vec<_>>().join(&t.t("feedback.fileSeparator", None))
}

#[derive(Clone, Default)]
pub struct GlobalFeedbackContext {
    pub host_id: Option<String>,
    pub authorize_session: Option<Arc<dyn Fn() -> Option<CancelFlag> + Send + Sync>>,
    pub global_feedback: bool,
}

pub struct FeedbackReceipt {
    host: Arc<dyn FeedbackToastHost>,
    api: Arc<dyn FeedbackApi>,
    t: Arc<dyn TranslatorLike>,
    feedback_id: i64,
    cancel: CancelFlag,
    handle_login_error: LoginErrorHandler,
    context: Option<GlobalFeedbackContext>,
    diagnostics: Mutex<Option<(String, Vec<u8>)>>,
    scope_bindings: Mutex<Vec<CancelRegistration>>,
}

impl FeedbackReceipt {
    pub(crate) fn bind_cancellation(&self, bindings: Vec<CancelRegistration>) {
        self.scope_bindings.lock().unwrap_or_else(|error| error.into_inner()).extend(bindings);
    }

    pub(crate) fn show_submitted(self: &Arc<Self>, attachments: Vec<FeedbackAttachment>) {
        let mut params = Map::new();
        params.insert("id".into(), json!(self.feedback_id));
        show_feedback_toast(self.host.clone(), json!({ "variant": "success", "title": self.t.t("feedback.submittedId", Some(&params)), "copyLink": { "url": self.feedback_id.to_string(), "label": self.t.t("feedback.copyId", None), "copiedLabel": self.t.t("warnings.copied", None) } }), &self.cancel);
        self.upload_background(attachments);
    }

    fn upload_background(self: &Arc<Self>, attachments: Vec<FeedbackAttachment>) {
        if attachments.is_empty() || self.cancel.is_aborted() { return; }
        let active = self.clone();
        std::thread::spawn(move || {
            let failed = active.upload(&attachments, "initial");
            if !failed.is_empty() { active.show_failed_attachments(failed); }
        });
    }

    fn upload(&self, files: &[FeedbackAttachment], attempt: &str) -> Vec<FeedbackAttachment> {
        let mut failed = Vec::new();
        for item in files {
            let started = Instant::now();
            let mut stage = match item { FeedbackAttachment::Session { .. } => "authorize", FeedbackAttachment::Diagnostics => "collect", _ => "upload" };
            let mut upload_cancel = self.cancel.clone();
            let mut bindings = Vec::new();
            let mut upload_id = None;
            let result = (|| {
                self.cancel.cancellation().check()?;
                match item {
                    FeedbackAttachment::Session { session_id } => {
                        if let Some(authorize) = self.context.as_ref().and_then(|context| context.authorize_session.as_ref()) {
                            let host_cancel = authorize().ok_or("ownership_unverified")?;
                            (upload_cancel, bindings) = self.cancel.linked(&host_cancel);
                        }
                        upload_cancel.cancellation().check()?;
                        stage = "upload";
                        let host = self.context.as_ref().filter(|context| context.global_feedback).and_then(|context| context.host_id.as_deref());
                        upload_id = Some(self.api.upload_feedback_session(self.feedback_id, session_id, host, &upload_cancel)?);
                    }
                    FeedbackAttachment::Media { name, mime, bytes } => {
                        upload_id = Some(self.api.upload_feedback_attachment(self.feedback_id, "media", name, mime, bytes, &upload_cancel)?);
                    }
                    FeedbackAttachment::DiagnosticsFile { name, bytes } => {
                        upload_id = Some(self.api.upload_feedback_attachment(self.feedback_id, "diagnostics", name, "application/zip", bytes, &upload_cancel)?);
                    }
                    FeedbackAttachment::Diagnostics => {
                        let mut diagnostics = self.diagnostics.lock().unwrap_or_else(|error| error.into_inner());
                        if diagnostics.is_none() { *diagnostics = Some(self.api.collect_diagnostics()?); }
                        upload_cancel.cancellation().check()?;
                        stage = "upload";
                        let (name, bytes) = diagnostics.as_ref().ok_or("Feedback diagnostics collection failed")?;
                        upload_id = Some(self.api.upload_feedback_attachment(self.feedback_id, "diagnostics", name, "application/zip", bytes, &upload_cancel)?);
                    }
                }
                upload_cancel.cancellation().check()
            })();
            let mut properties = json!({
                "emitter": "client", "feedback_id": self.feedback_id, "attempt": attempt,
                "stage": stage, "duration_ms": started.elapsed().as_millis() as u64,
                "outcome": if result.is_ok() { "succeeded" } else if upload_cancel.is_aborted() { "aborted" } else { "failed" },
            });
            match item {
                FeedbackAttachment::Session { session_id } => {
                    properties["attachment_kind"] = json!("session");
                    properties["session_id"] = json!(session_id);
                    properties["host_kind"] = json!(if self.context.as_ref().is_some_and(|context| context.host_id.is_some()) { "ssh" } else { "local" });
                }
                FeedbackAttachment::Media { mime, bytes, .. } => {
                    properties["attachment_kind"] = json!("media");
                    properties["media_kind"] = json!(if mime.starts_with("video/") { "video" } else { "image" });
                    properties["size_bytes"] = json!(bytes.len());
                }
                FeedbackAttachment::Diagnostics | FeedbackAttachment::DiagnosticsFile { .. } => { properties["attachment_kind"] = json!("diagnostics"); }
            }
            if let Some(id) = upload_id { properties["upload_id"] = json!(id); }
            if let Err(error) = &result {
                let failure = crate::apps::desktop::src::renderer::lib::feedbackTelemetry::classify_feedback_transport_error(error, upload_cancel.is_aborted());
                properties["error_class"] = json!(if error == "ownership_unverified" && !upload_cancel.is_aborted() { "ownership_unverified".to_string() } else { failure.error_class });
                if let Some(code) = failure.error_code { properties["error_code"] = json!(code); }
                if let Some(status) = failure.http_status { properties["http_status"] = json!(status); }
                if error == "ownership_unverified" && !upload_cancel.is_aborted() { properties["outcome"] = json!("skipped"); }
            }
            crate::apps::desktop::src::main::diagnostics::track::track_desktop_event("feedback_attachment_upload", properties);
            drop(bindings);
            if let Err(error) = result {
                if self.cancel.is_aborted() { break; }
                let session = if let FeedbackAttachment::Session { session_id } = item { Some(session_id.as_str()) } else { None };
                (self.handle_login_error)(&error, session);
                failed.push(item.clone());
            }
        }
        failed
    }

    fn show_failed_attachments(self: &Arc<Self>, files: Vec<FeedbackAttachment>) {
        if self.cancel.is_aborted() { return; }
        let key = self.host.next_toast_key();
        let mut params = Map::new();
        params.insert("names".into(), json!(attachment_names(&*self.t, &files)));
        self.host.toast(json!({ "variant": "danger", "duration": 0, "title": self.t.t("feedback.uploadFailed", Some(&params)), "actions": [{ "label": self.t.t("feedback.retryUpload", None) }] }), key, self.cancel.clone());
        let receipt = self.clone();
        self.host.set_action(key, Arc::new(move || {
            let receipt = receipt.clone();
            let files = files.clone();
            if !receipt.host.dismiss_toast_by_key(key) || receipt.cancel.is_aborted() { return; }
            std::thread::spawn(move || receipt.retry(&files));
        }));
    }

    fn retry(self: Arc<Self>, files: &[FeedbackAttachment]) {
        let dismiss_progress = show_feedback_toast(self.host.clone(), json!({ "layout": "bar", "title": self.t.t("feedback.uploading", None), "running": true, "duration": 0 }), &self.cancel);
        let failed = self.upload(files, "retry");
        if !dismiss_progress() || self.cancel.is_aborted() { return; }
        if !failed.is_empty() { self.show_failed_attachments(failed); }
        else {
            let mut params = Map::new();
            params.insert("names".into(), json!(attachment_names(&*self.t, files)));
            show_feedback_toast(self.host.clone(), json!({ "variant": "success", "title": self.t.t("feedback.uploadComplete", Some(&params)) }), &self.cancel);
        }
    }
}

pub fn show_feedback_receipt(
    host: Arc<dyn FeedbackToastHost>, api: Arc<dyn FeedbackApi>, t: Arc<dyn TranslatorLike>,
    feedback_id: i64, attachments: Vec<FeedbackAttachment>, cancel: CancelFlag,
    handle_login_error: LoginErrorHandler, context: Option<GlobalFeedbackContext>,
) -> Arc<FeedbackReceipt> {
    let receipt = Arc::new(FeedbackReceipt { host, api, t, feedback_id, cancel, handle_login_error, context, diagnostics: Mutex::new(None), scope_bindings: Mutex::new(Vec::new()) });
    receipt.show_submitted(attachments);
    receipt
}

pub fn retry_failed_feedback_upload(receipt: Arc<FeedbackReceipt>, files: &[FeedbackAttachment], dismiss_failure: &dyn Fn() -> bool) {
    if dismiss_failure() { receipt.retry(files); }
}

struct NativeAccount {
    user_id: String,
    signal: CancelFlag,
}

fn native_accounts() -> &'static Mutex<BTreeMap<(usize, Option<String>), NativeAccount>> {
    static ACCOUNTS: OnceLock<Mutex<BTreeMap<(usize, Option<String>), NativeAccount>>> = OnceLock::new();
    ACCOUNTS.get_or_init(Default::default)
}

pub fn clear_native_feedback_accounts(http: &Http) {
    let identity = Arc::as_ptr(&http.token) as usize;
    let mut accounts = native_accounts().lock().unwrap_or_else(|error| error.into_inner());
    let removed: Vec<_> = accounts.keys().filter(|(owner, _)| *owner == identity).cloned().collect();
    let signals: Vec<_> = removed.into_iter().filter_map(|key| accounts.remove(&key).map(|account| account.signal)).collect();
    drop(accounts);
    for signal in signals { signal.abort(); }
    native_receipts().lock().unwrap_or_else(|error| error.into_inner()).retain(|context| context.identity != identity);
    DesktopFeedbackToastHost::default().snapshot();
}

pub fn observe_native_feedback_account(http: &Http, host: Option<&str>, user_id: Option<&str>) {
    let key = (Arc::as_ptr(&http.token) as usize, host.map(str::to_string));
    let mut accounts = native_accounts().lock().unwrap_or_else(|error| error.into_inner());
    let changed = accounts.get(&key).is_some_and(|account| Some(account.user_id.as_str()) != user_id);
    let previous = if changed { accounts.remove(&key).map(|account| account.signal) } else { None };
    if let Some(user_id) = user_id {
        accounts.entry(key).or_insert_with(|| NativeAccount { user_id: user_id.to_string(), signal: CancelFlag::new() });
    }
    drop(accounts);
    if let Some(previous) = previous { previous.abort(); }
}

pub(crate) fn native_feedback_account_id(http: &Http, host: Option<&str>, cancel: &CancelFlag) -> Result<String, String> {
    native_account(http, host, cancel).map(|(user_id, _)| user_id)
}

fn native_account(http: &Http, host: Option<&str>, cancel: &CancelFlag) -> Result<(String, CancelFlag), String> {
    let path = match host {
        Some(host) => format!("/api/v1/hosts/{}/proxy/api/v1/oauth/userinfo", crate::pathEncoding::url_escape_segment(host)),
        None => "/api/v1/oauth/userinfo".to_string(),
    };
    let info = http.request_timeout_cancellable("GET", &path, None, 40, cancel.cancellation())?;
    let user_id = match info["kind"].as_str() {
        Some("ok") => info["userInfo"]["userId"].as_str().filter(|value| !value.is_empty()).ok_or("Invalid feedback account response")?,
        Some("error") => {
            observe_native_feedback_account(http, host, None);
            crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::request_login(http, host);
            return Err("api code 40111: Feedback requires sign-in".to_string());
        }
        _ => return Err("Invalid feedback account response".to_string()),
    };
    observe_native_feedback_account(http, host, Some(user_id));
    let accounts = native_accounts().lock().unwrap_or_else(|error| error.into_inner());
    let account = accounts.get(&(Arc::as_ptr(&http.token) as usize, host.map(str::to_string))).filter(|account| account.user_id == user_id && !account.signal.is_aborted()).ok_or("Feedback account changed")?;
    Ok((user_id.to_string(), account.signal.clone()))
}

pub fn submit_native_feedback(http: Http, body: Value, attachments: Vec<FeedbackAttachment>, session_id: Option<String>, global_feedback: bool, locale: crate::i18n::Locale) -> Result<i64, String> {
    submit_native_feedback_with_identity(http, body, attachments, session_id, global_feedback, locale, CancelFlag::new()).map(|(feedback_id, _)| feedback_id)
}

pub fn submit_native_feedback_with_identity(http: Http, body: Value, attachments: Vec<FeedbackAttachment>, session_id: Option<String>, global_feedback: bool, locale: crate::i18n::Locale, pending: CancelFlag) -> Result<(i64, String), String> {
    let owner = session_id.as_deref().and_then(|session| http.host_router.ownerOf(session));
    let route_host = if global_feedback { None } else { owner.clone() };
    let (user_id, signal) = native_account(&http, route_host.as_deref(), &pending)?;
    let path = route_host.as_ref().map(|host| format!("/api/v1/hosts/{}/proxy/api/v1/feedback", crate::pathEncoding::url_escape_segment(host))).unwrap_or_else(|| "/api/v1/feedback".to_string());
    let (request_signal, _bindings) = signal.linked(&pending);
    let result = http.request_timeout_cancellable("POST", &path, Some(body), 40, request_signal.cancellation())?;
    request_signal.cancellation().check()?;
    let feedback_id = result["feedback_id"].as_i64().filter(|id| *id > 0).ok_or("Invalid feedback daemon response")?;
    start_native_feedback_receipt(http, feedback_id, attachments, session_id, owner, route_host, global_feedback, user_id.clone(), signal, locale);
    Ok((feedback_id, user_id))
}

pub fn start_native_feedback_receipt(http: Http, feedback_id: i64, attachments: Vec<FeedbackAttachment>, session_id: Option<String>, owner: Option<String>, route_host: Option<String>, global_feedback: bool, user_id: String, signal: CancelFlag, locale: crate::i18n::Locale) -> Arc<FeedbackReceipt> {
    let receipt_signal = CancelFlag::new();
    let child_signal = receipt_signal.clone();
    let binding = signal.on_abort(Arc::new(move || child_signal.abort()));
    let signal = receipt_signal;
    let authorization_owner = owner.clone();
    let authorize = session_id.clone().map(|session| {
        let user_id = user_id.clone();
        let http = http.clone();
        let route_host = route_host.clone();
        let signal = signal.clone();
        Arc::new(move || {
            if signal.is_aborted() || http.host_router.ownerOf(&session) != authorization_owner { return None; }
            let (current_user, _) = native_account(&http, route_host.as_deref(), &signal).ok()?;
            if current_user != user_id { return None; }
            let (host_user, host_signal) = native_account(&http, authorization_owner.as_deref(), &signal).ok()?;
            (host_user == user_id && !signal.is_aborted()).then_some(host_signal)
        }) as Arc<dyn Fn() -> Option<CancelFlag> + Send + Sync>
    });
    let mut api = DesktopFeedbackApi::new(http.clone());
    api.route_host = route_host;
    api.diagnostics.endpoint_addr = http.addr;
    api.diagnostics.locale = if locale == crate::i18n::Locale::Zh { "zh" } else { "en" }.to_string();
    let host = Arc::new(DesktopFeedbackToastHost::default());
    let translator = Arc::new(DesktopFeedbackTranslator(locale));
    let identity = Arc::as_ptr(&http.token) as usize;
    let api = Arc::new(api);
    let context = Some(GlobalFeedbackContext { host_id: owner, authorize_session: authorize, global_feedback });
    let login_api = api.clone();
    let handle_login_error: LoginErrorHandler = Arc::new(move |error, session| {
        if !error.starts_with("api code 40111:") { return false; }
        let owner = session.and_then(|session| login_api.http.host_router.ownerOf(session)).or_else(|| login_api.route_host.clone());
        crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::request_login(&login_api.http, owner.as_deref());
        true
    });
    let receipt = if global_feedback {
        show_feedback_receipt(host, api.clone(), translator, feedback_id, attachments, signal, handle_login_error, context)
    } else {
        let receipt = Arc::new(FeedbackReceipt { host, api: api.clone(), t: translator, feedback_id, cancel: signal, handle_login_error, context, diagnostics: Mutex::new(None), scope_bindings: Mutex::new(Vec::new()) });
        receipt.upload_background(attachments);
        receipt
    };
    receipt.scope_bindings.lock().unwrap_or_else(|error| error.into_inner()).push(binding);
    let mut receipts = native_receipts().lock().unwrap_or_else(|error| error.into_inner());
    receipts.retain(|context| !context.receipt.cancel.is_aborted());
    while receipts.len() >= 32 {
        if let Some(expired) = receipts.pop_front() { expired.receipt.cancel.abort(); }
    }
    receipts.push_back(NativeReceipt { identity, feedback_id, session_id, user_id, api, receipt: receipt.clone() });
    receipt
}

struct NativeReceipt {
    identity: usize,
    feedback_id: i64,
    session_id: Option<String>,
    user_id: String,
    api: Arc<DesktopFeedbackApi>,
    receipt: Arc<FeedbackReceipt>,
}

fn native_receipts() -> &'static Mutex<VecDeque<NativeReceipt>> {
    static RECEIPTS: OnceLock<Mutex<VecDeque<NativeReceipt>>> = OnceLock::new();
    RECEIPTS.get_or_init(Default::default)
}

pub fn upload_native_feedback_attachments(http: &Http, feedback_id: i64, files: Vec<FeedbackAttachment>) -> Result<(), String> {
    let identity = Arc::as_ptr(&http.token) as usize;
    let receipt = native_receipts().lock().unwrap_or_else(|error| error.into_inner()).iter()
        .find(|context| context.identity == identity && context.feedback_id == feedback_id && !context.receipt.cancel.is_aborted())
        .map(|context| context.receipt.clone()).ok_or("Feedback upload context has expired")?;
    let failed = receipt.upload(&files, "initial");
    if !failed.is_empty() { receipt.show_failed_attachments(failed); }
    Ok(())
}

pub fn update_native_feedback(http: &Http, feedback_id: i64, body: Value) -> Result<(), String> {
    let identity = Arc::as_ptr(&http.token) as usize;
    let (api, receipt, session_id, user_id) = native_receipts().lock().unwrap_or_else(|error| error.into_inner()).iter()
        .find(|context| context.identity == identity && context.feedback_id == feedback_id && !context.receipt.cancel.is_aborted())
        .map(|context| (context.api.clone(), context.receipt.clone(), context.session_id.clone(), context.user_id.clone()))
        .ok_or("Feedback update context has expired")?;
    let (current_user, _) = native_account(&api.http, api.route_host.as_deref(), &receipt.cancel)?;
    if current_user != user_id { receipt.cancel.abort(); return Err("Feedback account changed".to_string()); }
    if !receipt.context.as_ref().is_some_and(|context| context.global_feedback) {
        if let Some(session_id) = &session_id {
            if api.http.host_router.ownerOf(session_id) != api.route_host { return Err("Feedback session owner changed".to_string()); }
        }
    }
    let kind = body["kind"].as_str().filter(|kind| matches!(*kind, "cancel" | "details")).ok_or("Unsupported feedback update kind")?.to_string();
    let upload = kind == "details" && body["upload_session"].as_bool() == Some(true);
    let files = if upload { vec![FeedbackAttachment::Session { session_id: session_id.ok_or("Feedback session is unavailable")? }] } else { Vec::new() };
    let result = api.http.request_timeout_cancellable("PATCH", &api.route(&format!("/api/v1/feedback/{feedback_id}")), Some(body), 40, receipt.cancel.cancellation())?;
    receipt.cancel.cancellation().check()?;
    if result["feedback_id"].as_i64() != Some(feedback_id) { return Err("Invalid feedback update daemon response".to_string()); }
    match kind.as_str() {
        "cancel" => cancel_native_feedback_receipt(http, feedback_id),
        "details" => receipt.show_submitted(files),
        _ => return Err("Unsupported feedback update kind".to_string()),
    }
    Ok(())
}

pub fn cancel_native_feedback_receipt(http: &Http, feedback_id: i64) {
    let identity = Arc::as_ptr(&http.token) as usize;
    let mut receipts = native_receipts().lock().unwrap_or_else(|error| error.into_inner());
    let receipt = receipts.iter().find(|context| context.identity == identity && context.feedback_id == feedback_id).map(|context| context.receipt.clone());
    receipts.retain(|context| context.identity != identity || context.feedback_id != feedback_id);
    drop(receipts);
    if let Some(receipt) = receipt { receipt.cancel.abort(); }
}

impl crate::prelude::Desktop {
    pub(crate) fn feedback_receipts_el(&mut self, th: crate::prelude::Theme, cx: &mut gpui_kit::Context<Self>) -> gpui_kit::AnyElement {
        use crate::prelude::*;
        let host = DesktopFeedbackToastHost::default();
        let mut column = div().absolute().bottom(px(48.)).right(px(20.)).w(px(380.)).flex().flex_col().gap(px(8.));
        for record in host.snapshot() {
            let key = record.key;
            let close_host = host.clone();
            let title = record.options["title"].as_str().unwrap_or("").to_string();
            let mut card = div().id(("feedback-receipt", key)).p(px(12.)).rounded(px(10.)).bg(th.surface).border_1().border_color(th.line).shadow_md().flex().flex_col().gap(px(8.));
            card = card.child(div().flex().items_center().gap_2().child(div().flex_1().text_size(px(12.)).text_color(if record.options["variant"] == "danger" { th.danger } else { th.text }).child(title))
                .child(div().id(("feedback-receipt-dismiss", key)).cursor_pointer().child("×").on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| { close_host.dismiss_toast_by_key(key); cx.stop_propagation(); cx.notify(); }))));
            if let Some(action) = record.action {
                let label = record.options["actions"][0]["label"].as_str().unwrap_or("").to_string();
                card = card.child(div().id(("feedback-receipt-retry", key)).cursor_pointer().text_color(th.accent).text_size(px(12.)).child(label).on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| { action(); cx.stop_propagation(); cx.notify(); })));
            }
            if let Some(link) = record.options.get("copyLink") {
                let text = link["url"].as_str().unwrap_or("").to_string();
                let label = link["label"].as_str().unwrap_or("").to_string();
                card = card.child(div().id(("feedback-receipt-copy", key)).cursor_pointer().text_color(th.accent).text_size(px(12.)).child(label).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| { cx.write_to_clipboard(ClipboardItem::new_string(text.clone())); this.status = t(this.locale(), "warnings.copied").to_string(); cx.stop_propagation(); cx.notify(); })));
            }
            if record.options["running"].as_bool() == Some(true) { card = card.child(div().text_size(px(12.)).text_color(th.muted).child(t(self.locale(), "feedback.uploading"))); }
            column = column.child(card.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
        }
        column.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl TranslatorLike for () {
        fn t(&self, key: &str, params: Option<&Map<String, Value>>) -> String {
            params.and_then(|params| params.get("names")).and_then(Value::as_str).map(|names| format!("{key}:{names}")).unwrap_or_else(|| key.to_string())
        }
    }

    #[derive(Default)]
    struct Api { fail: AtomicBool, diagnostics: AtomicU64, uploaded: Mutex<Vec<String>> }
    impl FeedbackApi for Api {
        fn upload_feedback_session(&self, _: i64, session: &str, _: Option<&str>, cancel: &CancelFlag) -> Result<i64, String> { cancel.cancellation().check()?; self.uploaded.lock().unwrap().push(session.into()); Ok(3) }
        fn upload_feedback_attachment(&self, _: i64, kind: &str, _: &str, mime: &str, _: &[u8], cancel: &CancelFlag) -> Result<i64, String> {
            cancel.cancellation().check()?;
            self.uploaded.lock().unwrap().push(mime.into());
            if kind == "diagnostics" && self.fail.load(Ordering::SeqCst) { Err("upload failed".into()) } else { Ok(2) }
        }
        fn collect_diagnostics(&self) -> Result<(String, Vec<u8>), String> { self.diagnostics.fetch_add(1, Ordering::SeqCst); Ok(("diagnostics.zip".into(), vec![1])) }
    }

    fn receipt(api: Arc<Api>, context: Option<GlobalFeedbackContext>) -> Arc<FeedbackReceipt> {
        Arc::new(FeedbackReceipt { host: Arc::new(DesktopFeedbackToastHost(Arc::new(ToastState::default()))), api, t: Arc::new(()), feedback_id: 42, cancel: CancelFlag::new(), handle_login_error: Arc::new(|_, _| true), context, diagnostics: Mutex::new(None), scope_bindings: Mutex::new(Vec::new()) })
    }

    #[test]
    fn cancellation_propagates_to_transport_and_releases_bindings() {
        let source = CancelFlag::new();
        let other = CancelFlag::new();
        let (combined, bindings) = source.linked(&other);
        assert!(!combined.is_aborted());
        other.abort();
        assert!(combined.cancellation().is_cancelled());
        drop(bindings);
        assert!(source.0.listeners.lock().unwrap().is_empty());
    }

    #[test]
    fn denied_authorization_never_uploads_on_initial_or_retry() {
        let api = Arc::new(Api::default());
        let receipt = receipt(api.clone(), Some(GlobalFeedbackContext { authorize_session: Some(Arc::new(|| None)), ..Default::default() }));
        let files = [FeedbackAttachment::Session { session_id: "remote-session".into() }];
        assert_eq!(receipt.upload(&files, "initial"), files);
        assert_eq!(receipt.upload(&files, "retry"), files);
        assert!(api.uploaded.lock().unwrap().is_empty());
    }

    #[test]
    fn caches_diagnostics_across_failed_upload_attempts() {
        let api = Arc::new(Api::default());
        api.fail.store(true, Ordering::SeqCst);
        let receipt = receipt(api.clone(), None);
        let files = [FeedbackAttachment::Diagnostics];
        assert_eq!(receipt.upload(&files, "initial"), files);
        api.fail.store(false, Ordering::SeqCst);
        assert!(receipt.upload(&files, "retry").is_empty());
        assert_eq!(api.diagnostics.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn retains_media_mime_without_relying_on_filename() {
        let api = Arc::new(Api::default());
        let receipt = receipt(api.clone(), None);
        assert!(receipt.upload(&[FeedbackAttachment::Media { name: "clipboard".into(), mime: "image/png".into(), bytes: vec![1] }], "initial").is_empty());
        assert_eq!(*api.uploaded.lock().unwrap(), ["image/png"]);
    }

    #[test]
    fn cancelled_toast_is_hidden_and_dismissal_is_idempotent() {
        let host = Arc::new(DesktopFeedbackToastHost(Arc::new(ToastState::default())));
        let cancel = CancelFlag::new();
        let dismiss = show_feedback_toast(host.clone(), json!({"title":"receipt"}), &cancel);
        assert_eq!(host.snapshot().len(), 1);
        assert!(dismiss());
        assert!(!dismiss());
        show_feedback_toast(host.clone(), json!({"title":"cancelled"}), &cancel);
        cancel.abort();
        assert!(host.snapshot().is_empty());
    }
}
