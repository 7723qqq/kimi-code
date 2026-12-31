//! Port of `packages/app-client/src/composables/useOAuthLoginFlow.ts` (313 lines).
//!
//! The TS composable drives the device-code OAuth login: it starts the flow,
//! polls at the server interval, counts the expiry clock down, opens the
//! verification page through the auto-open driver, wakes on auth events and
//! cancels the daemon flow on dispose. Rust keeps the same state machine and
//! edge cases (a cancel while the start is in flight, three consecutive poll
//! failures, a superseded async open, a poll settling after dispose) over an
//! injectable host that owns the timers, clock, tracking, logging and the
//! three daemon requests. Request ids stand in for the awaited promises, so
//! every settlement is an explicit call.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::{Rc, Weak};

use crate::packages::app_client::src::lib::oauthAuthWake::{OAuthAuthWakeDriver, Unsubscribe};
use crate::packages::app_core::src::api::types::OAuthRegion;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useOAuthLoginFlow.ts";
pub const TS_LINES: usize = 313;

pub const TS_FUNCTIONS: &[&str] = &["useOAuthLoginFlow"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("OAuthFlowData", "interface"),
    ("OAuthLoginStartError", "interface"),
    ("OAuthLoginFlowCallbacks", "interface"),
    ("UseOAuthLoginFlowOptions", "interface"),
    ("OAuthLoginStep", "type"),
    ("OAuthLoginStartResult", "type"),
    ("useOAuthLoginFlow", "function"),
];

pub const MAX_CONSECUTIVE_POLL_FAILURES: u32 = 3;

/// TS `ref<OAuthLoginStep>('starting')`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OAuthLoginStep {
    #[default]
    Starting,
    DeviceCode,
    Success,
    Denied,
    Expired,
    Error,
}

impl OAuthLoginStep {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::DeviceCode => "device-code",
            Self::Success => "success",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Error => "error",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "starting" => Some(Self::Starting),
            "device-code" => Some(Self::DeviceCode),
            "success" => Some(Self::Success),
            "denied" => Some(Self::Denied),
            "expired" => Some(Self::Expired),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

pub const O_AUTH_LOGIN_STEP_VALUES: &[&str] = &["starting", "device-code", "success", "denied", "expired", "error"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OAuthFlowData {
    pub flowId: String,
    pub verificationUri: String,
    pub verificationUriComplete: String,
    pub userCode: String,
    pub expiresIn: f64,
    pub interval: f64,
}

/// The `status: 'pending'` arm of `OAuthLoginStartResult`: flow data plus the
/// provider and `expiresAt` the daemon adds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OAuthPendingStart {
    pub flowId: String,
    pub provider: String,
    pub verificationUri: String,
    pub verificationUriComplete: String,
    pub userCode: String,
    pub expiresIn: f64,
    pub interval: f64,
    pub expiresAt: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OAuthAuthenticatedStart {
    pub flowId: String,
    pub provider: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum OAuthLoginStartResult {
    Pending(OAuthPendingStart),
    Authenticated(OAuthAuthenticatedStart),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OAuthLoginStartError {
    pub error: String,
}

/// `OAuthLoginStartResult | OAuthLoginStartError`; the TS `null` arm is
/// `Option::None` on the settlement call.
#[derive(Clone, Debug, PartialEq)]
pub enum OAuthLoginStartResponse {
    Result(OAuthLoginStartResult),
    Error(OAuthLoginStartError),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OAuthPollStatus {
    #[default]
    Pending,
    Authenticated,
    Denied,
    Expired,
    Cancelled,
}

impl OAuthPollStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Authenticated => "authenticated",
            Self::Denied => "denied",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "authenticated" => Some(Self::Authenticated),
            "denied" => Some(Self::Denied),
            "expired" => Some(Self::Expired),
            "cancelled" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OAuthPollResult {
    pub flowId: String,
    pub status: OAuthPollStatus,
    pub resolvedAt: Option<String>,
    pub errorMessage: Option<String>,
}

/// `boolean | Promise<boolean>`: a promise open settles later through
/// [`OAuthLoginFlow::resolve_open_url`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenUrlResult {
    Boolean(bool),
    Promise(u64),
}

/// The TS `OAuthAutoOpenDriver` interface. `onGesture` is optional there, so it
/// has a no-op default; `settle` carries `opts.keepNavigated` as a flag.
pub trait OAuthAutoOpenDriver {
    fn on_gesture(&mut self) {}

    fn open_url(&mut self, url: &str, flow_id: &str) -> OpenUrlResult;

    fn settle(&mut self, ok: bool, keep_navigated: bool);
}

impl OAuthAutoOpenDriver for WebOAuthAutoOpen {
    fn on_gesture(&mut self) {
        WebOAuthAutoOpen::on_gesture(self)
    }

    fn open_url(&mut self, url: &str, flow_id: &str) -> OpenUrlResult {
        OpenUrlResult::Boolean(WebOAuthAutoOpen::open_url(self, url, flow_id))
    }

    fn settle(&mut self, ok: bool, keep_navigated: bool) {
        WebOAuthAutoOpen::settle(self, ok, keep_navigated)
    }
}

impl<W, O> OAuthAutoOpenDriver for DesktopOAuthAutoOpen<W, O>
where
    W: FnMut(&str) -> String,
    O: FnMut(&str) -> bool,
{
    fn open_url(&mut self, url: &str, flow_id: &str) -> OpenUrlResult {
        OpenUrlResult::Boolean(DesktopOAuthAutoOpen::open_url(self, url, flow_id))
    }

    fn settle(&mut self, ok: bool, keep_navigated: bool) {
        DesktopOAuthAutoOpen::settle(self, ok, keep_navigated)
    }
}

/// The three daemon requests of `OAuthLoginFlowCallbacks`. Each returns the id
/// of the pending promise; its outcome is delivered with the matching
/// `resolve_*` method.
pub trait OAuthLoginFlowCallbacks {
    fn start_oauth_login(&mut self, region: Option<&OAuthRegion>) -> u64;
    fn poll_oauth_login(&mut self) -> u64;
    fn cancel_oauth_login(&mut self) -> u64;
}

/// The injectable browser/daemon surface: timers and clock replace
/// `setTimeout`/`setInterval`/`Date.now`, and tracking/logging replace
/// `track`/`logWarn`.
pub trait OAuthLoginHost: OAuthLoginFlowCallbacks {
    fn now_ms(&self) -> u64;
    fn set_timeout(&mut self, delay_ms: u64) -> u64;
    fn clear_timeout(&mut self, timer: u64);
    fn set_interval(&mut self, delay_ms: u64) -> u64;
    fn clear_interval(&mut self, timer: u64);
    fn track(&mut self, event: &str, payload: Value);
    fn log_warn(&mut self, message: &str, error: &Value);
}

#[derive(Default)]
pub struct DesktopOAuthLoginHost {
    pub next_id: u64,
    pub active_timers: std::collections::BTreeSet<u64>,
    pub active_intervals: std::collections::BTreeSet<u64>,
}

impl OAuthLoginFlowCallbacks for DesktopOAuthLoginHost {
    fn start_oauth_login(&mut self, _region: Option<&OAuthRegion>) -> u64 { self.next_id += 1; self.next_id }
    fn poll_oauth_login(&mut self) -> u64 { self.next_id += 1; self.next_id }
    fn cancel_oauth_login(&mut self) -> u64 { self.next_id += 1; self.next_id }
}

impl OAuthLoginHost for DesktopOAuthLoginHost {
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
    fn set_timeout(&mut self, _delay_ms: u64) -> u64 {
        self.next_id += 1;
        self.active_timers.insert(self.next_id);
        self.next_id
    }
    fn clear_timeout(&mut self, timer: u64) { self.active_timers.remove(&timer); }
    fn set_interval(&mut self, _delay_ms: u64) -> u64 {
        self.next_id += 1;
        self.active_intervals.insert(self.next_id);
        self.next_id
    }
    fn clear_interval(&mut self, timer: u64) { self.active_intervals.remove(&timer); }
    fn track(&mut self, event: &str, payload: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
    fn log_warn(&mut self, message: &str, error: &Value) {
        crate::apps::desktop::src::main::diagnostics::log::warn(&format!("{message}: {error}"));
    }
}

/// `UseOAuthLoginFlowOptions` minus the daemon callbacks, which live on
/// [`OAuthLoginHost`].
pub struct UseOAuthLoginFlowOptions {
    pub on_success: Option<Box<dyn FnMut()>>,
    pub success_dwell_ms: Option<u64>,
    pub auto_open: Option<Box<dyn OAuthAutoOpenDriver>>,
    pub auth_wake: Option<Box<dyn OAuthAuthWakeDriver>>,
}

impl Default for UseOAuthLoginFlowOptions {
    fn default() -> Self {
        Self {
            on_success: None,
            success_dwell_ms: None,
            auto_open: None,
            auth_wake: None,
        }
    }
}

/// `error instanceof Error ? error.message : String(error)` for the rejection
/// values a JSON-shaped bridge can carry.
pub fn js_error_message(error: &Value) -> String {
    match error {
        Value::String(text) => text.clone(),
        Value::Object(map) => match map.get("message") {
            Some(Value::String(message)) => message.clone(),
            _ => "[object Object]".to_string(),
        },
        Value::Array(items) => items.iter().map(js_string_item).collect::<Vec<_>>().join(","),
        other => js_string_scalar(other),
    }
}

fn js_string_item(item: &Value) -> String {
    match item {
        Value::Null => String::new(),
        other => js_string_scalar(other),
    }
}

fn js_string_scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        Value::Array(items) => items.iter().map(js_string_item).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// `setTimeout` delay for a server interval in seconds: non-positive and NaN
/// delays clamp to 0 like the browser.
fn interval_ms(interval_sec: f64) -> u64 {
    let ms = interval_sec * 1000.0;
    if ms.is_nan() || ms <= 0.0 {
        0
    } else {
        ms as u64
    }
}

struct OAuthLoginFlowState {
    pub step: OAuthLoginStep,
    pub poll_error: bool,
    pub error_message: Option<String>,
    pub flow: Option<OAuthFlowData>,
    pub seconds_left: f64,
    pub auto_open_blocked: bool,

    host: Box<dyn OAuthLoginHost>,
    on_success: Option<Box<dyn FnMut()>>,
    success_dwell_ms: Option<u64>,
    auto_open: Option<Box<dyn OAuthAutoOpenDriver>>,
    auth_wake: Option<Box<dyn OAuthAuthWakeDriver>>,
    self_weak: Weak<RefCell<OAuthLoginFlowState>>,

    poll_timer: Option<(u64, f64)>,
    countdown_timer: Option<u64>,
    success_timer: Option<u64>,
    consecutive_poll_failures: u32,
    flow_started_at: u64,
    flow_cancelled: bool,
    active_region: Option<OAuthRegion>,
    poll_in_flight: bool,
    wake_unsubscribe: Option<Unsubscribe>,
    /// A wake that fired while the state was borrowed (during `subscribe`).
    wake_deferred: Rc<Cell<bool>>,
    disposed: bool,

    pending_starts: BTreeSet<u64>,
    pending_polls: BTreeMap<u64, f64>,
    pending_cancels: BTreeSet<u64>,
    pending_opens: BTreeMap<u64, String>,
}

impl OAuthLoginFlowState {
    fn new(host: Box<dyn OAuthLoginHost>, options: UseOAuthLoginFlowOptions) -> Self {
        Self {
            step: OAuthLoginStep::Starting,
            poll_error: false,
            error_message: None,
            flow: None,
            seconds_left: 0.0,
            auto_open_blocked: false,
            host,
            on_success: options.on_success,
            success_dwell_ms: options.success_dwell_ms,
            auto_open: options.auto_open,
            auth_wake: options.auth_wake,
            self_weak: Weak::new(),
            poll_timer: None,
            countdown_timer: None,
            success_timer: None,
            consecutive_poll_failures: 0,
            flow_started_at: 0,
            flow_cancelled: false,
            active_region: None,
            poll_in_flight: false,
            wake_unsubscribe: None,
            wake_deferred: Rc::new(Cell::new(false)),
            disposed: false,
            pending_starts: BTreeSet::new(),
            pending_polls: BTreeMap::new(),
            pending_cancels: BTreeSet::new(),
            pending_opens: BTreeMap::new(),
        }
    }

    fn duration_ms(&self) -> i64 {
        self.host.now_ms() as i64 - self.flow_started_at as i64
    }

    fn track_step(&mut self, stage: &str, ok: Option<bool>, duration_ms: i64, error_class: Option<&str>) {
        let mut payload = serde_json::Map::new();
        payload.insert("stage".to_string(), json!(stage));
        if let Some(ok) = ok {
            payload.insert("ok".to_string(), json!(ok));
        }
        payload.insert("method".to_string(), json!("oauth"));
        payload.insert("duration_ms".to_string(), json!(duration_ms));
        if let Some(error_class) = error_class {
            payload.insert("error_class".to_string(), json!(error_class));
        }
        self.host.track("oauth_login_step", Value::Object(payload));
    }

    fn stop_timers(&mut self) {
        if let Some((timer, _)) = self.poll_timer.take() {
            self.host.clear_timeout(timer);
        }
        if let Some(timer) = self.countdown_timer.take() {
            self.host.clear_interval(timer);
        }
        if let Some(timer) = self.success_timer.take() {
            self.host.clear_timeout(timer);
        }
    }

    fn reach_success(&mut self, dwell_ms: u64) {
        self.stop_timers();
        self.drop_auth_wake();
        self.step = OAuthLoginStep::Success;
        let duration = self.duration_ms();
        self.track_step("success", Some(true), duration, None);
        let delay = self.success_dwell_ms.unwrap_or(dwell_ms);
        self.success_timer = Some(self.host.set_timeout(delay));
    }

    fn start_countdown(&mut self) {
        if let Some(timer) = self.countdown_timer.take() {
            self.host.clear_interval(timer);
        }
        self.countdown_timer = Some(self.host.set_interval(1000));
    }

    fn drop_auth_wake(&mut self) {
        if let Some(unsubscribe) = self.wake_unsubscribe.take() {
            unsubscribe();
        }
    }

    fn fail_start(&mut self, message: Option<String>) {
        self.stop_timers();
        self.drop_auth_wake();
        self.error_message = message;
        self.step = OAuthLoginStep::Error;
        if let Some(driver) = self.auto_open.as_mut() {
            driver.settle(false, false);
        }
        let duration = self.duration_ms();
        self.track_step("error", Some(false), duration, Some("start_failed"));
    }

    fn cancel_on_daemon(&mut self) -> u64 {
        let request = self.host.cancel_oauth_login();
        self.pending_cancels.insert(request);
        request
    }

    fn schedule_next_poll(&mut self, interval_sec: f64) {
        if let Some((timer, _)) = self.poll_timer.take() {
            self.host.clear_timeout(timer);
        }
        let timer = self.host.set_timeout(interval_ms(interval_sec));
        self.poll_timer = Some((timer, interval_sec));
    }

    fn run_poll_once(&mut self, interval_sec: f64) -> u64 {
        self.poll_in_flight = true;
        let request = self.host.poll_oauth_login();
        self.pending_polls.insert(request, interval_sec);
        request
    }

    fn poll_now(&mut self) -> Option<u64> {
        if self.step != OAuthLoginStep::DeviceCode || self.flow.is_none() {
            return None;
        }
        if self.flow_cancelled || self.poll_in_flight {
            return None;
        }
        if let Some((timer, _)) = self.poll_timer.take() {
            self.host.clear_timeout(timer);
        }
        let interval = self.flow.as_ref().map(|flow| flow.interval).unwrap_or(0.0);
        Some(self.run_poll_once(interval))
    }

    fn resolve_poll(&mut self, request_id: u64, result: Result<Option<OAuthPollResult>, Value>) {
        let Some(interval_sec) = self.pending_polls.remove(&request_id) else {
            return;
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.host.log_warn("[kimi-code] polling the OAuth login failed", &error);
                None
            }
        };
        if self.disposed || self.flow_cancelled {
            self.poll_in_flight = false;
            return;
        }
        self.apply_poll_result(result, interval_sec);
        self.poll_in_flight = false;
    }

    fn apply_poll_result(&mut self, result: Option<OAuthPollResult>, interval_sec: f64) {
        let Some(result) = result else {
            self.consecutive_poll_failures += 1;
            if self.consecutive_poll_failures >= MAX_CONSECUTIVE_POLL_FAILURES {
                self.stop_timers();
                self.drop_auth_wake();
                self.poll_error = true;
                self.step = OAuthLoginStep::Error;
                if let Some(driver) = self.auto_open.as_mut() {
                    driver.settle(false, true);
                }
                let duration = self.duration_ms();
                self.track_step("error", Some(false), duration, Some("poll_failed"));
                return;
            }
            self.schedule_next_poll(interval_sec);
            return;
        };
        self.consecutive_poll_failures = 0;
        match result.status {
            OAuthPollStatus::Authenticated => self.reach_success(1200),
            OAuthPollStatus::Denied => {
                self.stop_timers();
                self.drop_auth_wake();
                self.step = OAuthLoginStep::Denied;
                if let Some(driver) = self.auto_open.as_mut() {
                    driver.settle(false, false);
                }
                let duration = self.duration_ms();
                self.track_step("denied", Some(false), duration, Some("denied"));
            }
            OAuthPollStatus::Expired | OAuthPollStatus::Cancelled => {
                self.stop_timers();
                self.drop_auth_wake();
                self.step = OAuthLoginStep::Expired;
                if let Some(driver) = self.auto_open.as_mut() {
                    driver.settle(false, false);
                }
                let duration = self.duration_ms();
                let error_class = if result.status == OAuthPollStatus::Cancelled { "cancelled" } else { "expired" };
                self.track_step("expired", Some(false), duration, Some(error_class));
            }
            OAuthPollStatus::Pending => self.schedule_next_poll(interval_sec),
        }
    }

    fn start_flow(&mut self, region: Option<&OAuthRegion>) -> u64 {
        if let Some(region) = region {
            self.active_region = Some(region.clone());
        }
        self.stop_timers();
        self.drop_auth_wake();
        self.flow = None;
        self.poll_error = false;
        self.error_message = None;
        self.consecutive_poll_failures = 0;
        self.flow_cancelled = false;
        self.flow_started_at = self.host.now_ms();
        self.step = OAuthLoginStep::Starting;
        self.auto_open_blocked = false;
        if let Some(driver) = self.auto_open.as_mut() {
            driver.on_gesture();
        }
        self.track_step("starting", None, 0, None);
        let active_region = self.active_region.clone();
        let request = self.host.start_oauth_login(active_region.as_ref());
        self.pending_starts.insert(request);
        request
    }

    fn resolve_start(&mut self, request_id: u64, result: Result<Option<OAuthLoginStartResponse>, Value>) {
        if !self.pending_starts.remove(&request_id) {
            return;
        }
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                if self.disposed {
                    return;
                }
                let message = js_error_message(&error);
                self.fail_start(Some(message));
                return;
            }
        };
        if self.disposed || self.flow_cancelled {
            if matches!(
                response.as_ref(),
                Some(OAuthLoginStartResponse::Result(OAuthLoginStartResult::Pending(_)))
            ) {
                self.cancel_on_daemon();
            }
            return;
        }
        let Some(response) = response else {
            self.fail_start(None);
            return;
        };
        let start = match response {
            OAuthLoginStartResponse::Error(error) => {
                self.fail_start(Some(error.error));
                return;
            }
            OAuthLoginStartResponse::Result(start) => start,
        };
        match start {
            OAuthLoginStartResult::Authenticated(_) => {
                if let Some(driver) = self.auto_open.as_mut() {
                    driver.settle(true, false);
                }
                self.reach_success(800);
            }
            OAuthLoginStartResult::Pending(pending) => {
                self.flow = Some(OAuthFlowData {
                    flowId: pending.flowId.clone(),
                    verificationUri: pending.verificationUri.clone(),
                    verificationUriComplete: pending.verificationUriComplete.clone(),
                    userCode: pending.userCode.clone(),
                    expiresIn: pending.expiresIn,
                    interval: pending.interval,
                });
                self.seconds_left = pending.expiresIn;
                self.step = OAuthLoginStep::DeviceCode;
                let duration = self.duration_ms();
                self.track_step("device-code", None, duration, None);
                let opened = match self.auto_open.as_mut() {
                    Some(driver) => Some(driver.open_url(&pending.verificationUriComplete, &pending.flowId)),
                    None => None,
                };
                match opened {
                    Some(OpenUrlResult::Boolean(false)) => self.auto_open_blocked = true,
                    Some(OpenUrlResult::Promise(promise)) => {
                        self.pending_opens.insert(promise, pending.flowId.clone());
                    }
                    _ => {}
                }
                self.start_countdown();
                self.schedule_next_poll(pending.interval);
                self.subscribe_auth_wake();
            }
        }
    }

    fn subscribe_auth_wake(&mut self) {
        let weak = self.self_weak.clone();
        let deferred = self.wake_deferred.clone();
        let run: Arc<dyn Fn()> = Arc::new(move || {
            if let Some(core) = weak.upgrade() {
                match core.try_borrow_mut() {
                    Ok(mut core) => {
                        let _ = core.poll_now();
                    }
                    // A wake fired synchronously from `subscribe` re-enters while
                    // this state is borrowed; the TS closure would poll at once,
                    // so defer it to the end of the subscription.
                    Err(_) => deferred.set(true),
                }
            }
        });
        let unsubscribe = match self.auth_wake.as_ref() {
            Some(wake) => Some(wake.subscribe(run)),
            None => None,
        };
        self.wake_unsubscribe = unsubscribe;
        if self.wake_deferred.replace(false) {
            let _ = self.poll_now();
        }
    }

    fn resolve_open_url(&mut self, promise_id: u64, ok: bool) {
        let Some(flow_id) = self.pending_opens.remove(&promise_id) else {
            return;
        };
        if !ok && !self.disposed && self.flow.as_ref().map(|flow| flow.flowId.as_str()) == Some(flow_id.as_str()) {
            self.auto_open_blocked = true;
        }
    }

    fn cancel_flow(&mut self) -> Option<u64> {
        if self.step == OAuthLoginStep::Success {
            return None;
        }
        self.stop_timers();
        self.drop_auth_wake();
        if let Some(driver) = self.auto_open.as_mut() {
            driver.settle(false, false);
        }
        if self.flow_cancelled {
            return None;
        }
        self.flow_cancelled = true;
        if self.step != OAuthLoginStep::DeviceCode {
            return None;
        }
        let duration = self.duration_ms();
        self.track_step("expired", Some(false), duration, Some("cancelled"));
        Some(self.cancel_on_daemon())
    }

    fn dispose(&mut self) {
        self.disposed = true;
        let _ = self.cancel_flow();
    }

    fn resolve_cancel(&mut self, request_id: u64, result: Result<(), Value>) {
        if !self.pending_cancels.remove(&request_id) {
            return;
        }
        if let Err(error) = result {
            self.host.log_warn("[kimi-code] cancelling the OAuth login failed", &error);
        }
    }

    fn on_poll_timer(&mut self, timer_id: u64) -> Option<u64> {
        let interval = match self.poll_timer {
            Some((id, interval)) if id == timer_id => interval,
            _ => return None,
        };
        self.poll_timer = None;
        Some(self.run_poll_once(interval))
    }

    fn on_countdown_tick(&mut self, timer_id: u64) {
        if self.countdown_timer != Some(timer_id) {
            return;
        }
        if self.seconds_left > 0.0 {
            self.seconds_left -= 1.0;
        } else {
            self.host.clear_interval(timer_id);
            self.countdown_timer = None;
        }
    }

    fn on_success_timer(&mut self, timer_id: u64) {
        if self.success_timer != Some(timer_id) {
            return;
        }
        self.success_timer = None;
        if let Some(on_success) = self.on_success.as_mut() {
            on_success();
        }
    }
}

/// Handle over the shared flow state. The state is behind `Rc<RefCell<_>>` so
/// the auth-wake callback can re-enter [`poll_now`](Self::poll_now) the way the
/// TS closure calls `pollNow` directly.
pub struct OAuthLoginFlow {
    core: Rc<RefCell<OAuthLoginFlowState>>,
}

impl OAuthLoginFlow {
    pub fn new(host: Box<dyn OAuthLoginHost>, options: UseOAuthLoginFlowOptions) -> Self {
        let core = Rc::new(RefCell::new(OAuthLoginFlowState::new(host, options)));
        core.borrow_mut().self_weak = Rc::downgrade(&core);
        Self { core }
    }

    pub fn step(&self) -> OAuthLoginStep {
        self.core.borrow().step
    }

    pub fn poll_error(&self) -> bool {
        self.core.borrow().poll_error
    }

    pub fn error_message(&self) -> Option<String> {
        self.core.borrow().error_message.clone()
    }

    pub fn flow(&self) -> Option<OAuthFlowData> {
        self.core.borrow().flow.clone()
    }

    pub fn seconds_left(&self) -> f64 {
        self.core.borrow().seconds_left
    }

    pub fn auto_open_blocked(&self) -> bool {
        self.core.borrow().auto_open_blocked
    }

    pub fn start_flow(&mut self, region: Option<&OAuthRegion>) -> u64 {
        self.core.borrow_mut().start_flow(region)
    }

    pub fn cancel_flow(&mut self) -> Option<u64> {
        self.core.borrow_mut().cancel_flow()
    }

    pub fn poll_now(&mut self) -> Option<u64> {
        self.core.borrow_mut().poll_now()
    }

    /// TS `onScopeDispose`: marks the flow disposed, then cancels it.
    pub fn dispose(&mut self) {
        self.core.borrow_mut().dispose()
    }

    pub fn resolve_start(&mut self, request_id: u64, result: Result<Option<OAuthLoginStartResponse>, Value>) {
        self.core.borrow_mut().resolve_start(request_id, result)
    }

    pub fn resolve_poll(&mut self, request_id: u64, result: Result<Option<OAuthPollResult>, Value>) {
        self.core.borrow_mut().resolve_poll(request_id, result)
    }

    pub fn resolve_cancel(&mut self, request_id: u64, result: Result<(), Value>) {
        self.core.borrow_mut().resolve_cancel(request_id, result)
    }

    pub fn resolve_open_url(&mut self, promise_id: u64, ok: bool) {
        self.core.borrow_mut().resolve_open_url(promise_id, ok)
    }

    pub fn on_poll_timer(&mut self, timer_id: u64) -> Option<u64> {
        self.core.borrow_mut().on_poll_timer(timer_id)
    }

    pub fn on_countdown_tick(&mut self, timer_id: u64) {
        self.core.borrow_mut().on_countdown_tick(timer_id)
    }

    pub fn on_success_timer(&mut self, timer_id: u64) {
        self.core.borrow_mut().on_success_timer(timer_id)
    }
}

pub fn useOAuthLoginFlow(host: Box<dyn OAuthLoginHost>, options: UseOAuthLoginFlowOptions) -> OAuthLoginFlow {
    OAuthLoginFlow::new(host, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[derive(Default)]
    struct HostState {
        now: u64,
        next_id: u64,
        timeouts: Vec<(u64, u64)>,
        intervals: Vec<(u64, u64)>,
        cleared_timeouts: Vec<u64>,
        cleared_intervals: Vec<u64>,
        tracked: Vec<(String, Value)>,
        warnings: Vec<(String, Value)>,
        starts: Vec<(u64, Option<String>)>,
        polls: Vec<u64>,
        cancels: Vec<u64>,
    }

    struct FakeHost(Rc<RefCell<HostState>>);

    impl OAuthLoginFlowCallbacks for FakeHost {
        fn start_oauth_login(&mut self, region: Option<&OAuthRegion>) -> u64 {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.starts.push((id, region.cloned()));
            id
        }

        fn poll_oauth_login(&mut self) -> u64 {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.polls.push(id);
            id
        }

        fn cancel_oauth_login(&mut self) -> u64 {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.cancels.push(id);
            id
        }
    }

    impl OAuthLoginHost for FakeHost {
        fn now_ms(&self) -> u64 {
            self.0.borrow().now
        }

        fn set_timeout(&mut self, delay_ms: u64) -> u64 {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.timeouts.push((id, delay_ms));
            id
        }

        fn clear_timeout(&mut self, timer: u64) {
            self.0.borrow_mut().cleared_timeouts.push(timer);
        }

        fn set_interval(&mut self, delay_ms: u64) -> u64 {
            let mut state = self.0.borrow_mut();
            state.next_id += 1;
            let id = state.next_id;
            state.intervals.push((id, delay_ms));
            id
        }

        fn clear_interval(&mut self, timer: u64) {
            self.0.borrow_mut().cleared_intervals.push(timer);
        }

        fn track(&mut self, event: &str, payload: Value) {
            self.0.borrow_mut().tracked.push((event.to_string(), payload));
        }

        fn log_warn(&mut self, message: &str, error: &Value) {
            self.0.borrow_mut().warnings.push((message.to_string(), error.clone()));
        }
    }

    #[derive(Default)]
    struct DriverState {
        gestures: usize,
        opens: Vec<(String, String)>,
        settled: Vec<(bool, bool)>,
        open_results: Vec<OpenUrlResult>,
    }

    struct FakeDriver(Rc<RefCell<DriverState>>);

    impl OAuthAutoOpenDriver for FakeDriver {
        fn on_gesture(&mut self) {
            self.0.borrow_mut().gestures += 1;
        }

        fn open_url(&mut self, url: &str, flow_id: &str) -> OpenUrlResult {
            let mut state = self.0.borrow_mut();
            state.opens.push((url.to_string(), flow_id.to_string()));
            if state.open_results.is_empty() {
                OpenUrlResult::Boolean(true)
            } else {
                state.open_results.remove(0)
            }
        }

        fn settle(&mut self, ok: bool, keep_navigated: bool) {
            self.0.borrow_mut().settled.push((ok, keep_navigated));
        }
    }

    #[derive(Default)]
    struct WakeState {
        run: Option<Arc<dyn Fn()>>,
        subscribes: usize,
        unsubscribes: usize,
    }

    impl WakeState {
        fn fire(&self) {
            if let Some(run) = self.run.clone() {
                run();
            }
        }
    }

    struct FakeWake(Rc<RefCell<WakeState>>);

    impl OAuthAuthWakeDriver for FakeWake {
        fn subscribe(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
            let state = self.0.clone();
            {
                let mut state = state.borrow_mut();
                state.run = Some(run);
                state.subscribes += 1;
            }
            Box::new(move || {
                let mut state = state.borrow_mut();
                state.run = None;
                state.unsubscribes += 1;
            })
        }
    }

    struct Harness {
        login: OAuthLoginFlow,
        host: Rc<RefCell<HostState>>,
        driver: Rc<RefCell<DriverState>>,
        wake: Rc<RefCell<WakeState>>,
        successes: Rc<Cell<usize>>,
    }

    fn harness() -> Harness {
        harness_with(true, true, None)
    }

    fn harness_with(driver_enabled: bool, wake_enabled: bool, success_dwell_ms: Option<u64>) -> Harness {
        let host = Rc::new(RefCell::new(HostState::default()));
        let driver = Rc::new(RefCell::new(DriverState::default()));
        let wake = Rc::new(RefCell::new(WakeState::default()));
        let successes = Rc::new(Cell::new(0));
        let success_count = successes.clone();
        let options = UseOAuthLoginFlowOptions {
            on_success: Some(Box::new(move || success_count.set(success_count.get() + 1))),
            success_dwell_ms,
            auto_open: if driver_enabled {
                Some(Box::new(FakeDriver(driver.clone())))
            } else {
                None
            },
            auth_wake: if wake_enabled {
                Some(Box::new(FakeWake(wake.clone())))
            } else {
                None
            },
        };
        let login = useOAuthLoginFlow(Box::new(FakeHost(host.clone())), options);
        Harness {
            login,
            host,
            driver,
            wake,
            successes,
        }
    }

    fn pending_start(flow_id: &str) -> Option<OAuthLoginStartResponse> {
        Some(OAuthLoginStartResponse::Result(OAuthLoginStartResult::Pending(OAuthPendingStart {
            flowId: flow_id.to_string(),
            provider: "kimi-code".to_string(),
            verificationUri: "https://example.com/device".to_string(),
            verificationUriComplete: "https://example.com/device?code=ABCD".to_string(),
            userCode: "ABCD-EFGH".to_string(),
            expiresIn: 900.0,
            interval: 5.0,
            expiresAt: "2026-01-01T00:00:00Z".to_string(),
        })))
    }

    fn authenticated_start() -> Option<OAuthLoginStartResponse> {
        Some(OAuthLoginStartResponse::Result(OAuthLoginStartResult::Authenticated(
            OAuthAuthenticatedStart {
                flowId: "oauth_1".to_string(),
                provider: "kimi-code".to_string(),
            },
        )))
    }

    fn poll(status: OAuthPollStatus) -> Option<OAuthPollResult> {
        Some(OAuthPollResult {
            flowId: "oauth_1".to_string(),
            status,
            resolvedAt: None,
            errorMessage: None,
        })
    }

    fn last_timeout(h: &Harness) -> (u64, u64) {
        *h.host.borrow().timeouts.last().expect("a timeout was scheduled")
    }

    fn last_interval(h: &Harness) -> (u64, u64) {
        *h.host.borrow().intervals.last().expect("an interval was scheduled")
    }

    fn start_pending(h: &mut Harness, flow_id: &str) -> u64 {
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(pending_start(flow_id)));
        request
    }

    #[core::prelude::v1::test]
    fn enters_device_code_and_schedules_poll_and_countdown() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        assert_eq!(h.login.step(), OAuthLoginStep::Starting);
        h.login.resolve_start(request, Ok(pending_start("oauth_1")));
        assert_eq!(h.login.step(), OAuthLoginStep::DeviceCode);
        assert_eq!(h.login.flow().unwrap().userCode, "ABCD-EFGH");
        assert_eq!(h.login.seconds_left(), 900.0);
        assert_eq!(last_timeout(&h).1, 5000);
        assert_eq!(last_interval(&h).1, 1000);
        assert_eq!(h.wake.borrow().subscribes, 1);
    }

    #[core::prelude::v1::test]
    fn keeps_the_last_region_for_later_starts() {
        let mut h = harness_with(false, false, None);
        let first = h.login.start_flow(Some(&"cn".to_string()));
        h.login.resolve_start(first, Ok(None));
        let second = h.login.start_flow(None);
        h.login.resolve_start(second, Ok(None));
        let starts = h.host.borrow().starts.clone();
        assert_eq!(starts.len(), 2);
        assert_eq!(starts[0].1.as_deref(), Some("cn"));
        assert_eq!(starts[1].1.as_deref(), Some("cn"));
    }

    #[core::prelude::v1::test]
    fn fast_path_settles_true_and_dwells_before_success() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(authenticated_start()));
        assert_eq!(h.login.step(), OAuthLoginStep::Success);
        assert_eq!(h.driver.borrow().settled, vec![(true, false)]);
        assert!(h.driver.borrow().opens.is_empty());
        assert_eq!(h.driver.borrow().gestures, 1);
        assert_eq!(h.successes.get(), 0);
        let (timer, delay) = last_timeout(&h);
        assert_eq!(delay, 800);
        h.login.on_success_timer(timer);
        assert_eq!(h.successes.get(), 1);
    }

    #[core::prelude::v1::test]
    fn success_dwell_override_wins_over_the_step_default() {
        let mut h = harness_with(false, false, Some(0));
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(authenticated_start()));
        let (timer, delay) = last_timeout(&h);
        assert_eq!(delay, 0);
        h.login.on_success_timer(timer);
        assert_eq!(h.successes.get(), 1);
    }

    #[core::prelude::v1::test]
    fn start_null_and_error_enter_error_step() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(None));
        assert_eq!(h.login.step(), OAuthLoginStep::Error);
        assert_eq!(h.login.error_message(), None);
        assert!(!h.login.poll_error());
        assert_eq!(h.driver.borrow().settled, vec![(false, false)]);

        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(
            request,
            Ok(Some(OAuthLoginStartResponse::Error(OAuthLoginStartError {
                error: "Device authorization failed (HTTP 404): unknown".to_string(),
            }))),
        );
        assert_eq!(h.login.step(), OAuthLoginStep::Error);
        assert_eq!(
            h.login.error_message().as_deref(),
            Some("Device authorization failed (HTTP 404): unknown")
        );
    }

    #[core::prelude::v1::test]
    fn start_rejection_reports_the_error_message() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Err(json!({ "message": "No SSH host is signing in" })));
        assert_eq!(h.login.step(), OAuthLoginStep::Error);
        assert_eq!(h.login.error_message().as_deref(), Some("No SSH host is signing in"));
        assert_eq!(h.driver.borrow().settled, vec![(false, false)]);
        assert!(h.driver.borrow().opens.is_empty());
    }

    #[core::prelude::v1::test]
    fn poll_authenticates_and_tracks_the_flow_duration() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let timer = last_timeout(&h).0;
        h.host.borrow_mut().now = 5000;
        let poll_id = h.login.on_poll_timer(timer).expect("the poll is issued");
        h.login.resolve_poll(poll_id, Ok(poll(OAuthPollStatus::Authenticated)));
        assert_eq!(h.login.step(), OAuthLoginStep::Success);
        let tracked = h.host.borrow().tracked.clone();
        assert_eq!(tracked.len(), 3);
        assert_eq!(tracked[0].0, "oauth_login_step");
        assert_eq!(tracked[0].1, json!({ "stage": "starting", "method": "oauth", "duration_ms": 0 }));
        assert_eq!(tracked[1].1, json!({ "stage": "device-code", "method": "oauth", "duration_ms": 0 }));
        assert_eq!(
            tracked[2].1,
            json!({ "stage": "success", "ok": true, "method": "oauth", "duration_ms": 5000 })
        );
    }

    #[core::prelude::v1::test]
    fn poll_denied_expired_and_cancelled_stop_polling() {
        for (status, expected, error_class) in [
            (OAuthPollStatus::Denied, OAuthLoginStep::Denied, "denied"),
            (OAuthPollStatus::Expired, OAuthLoginStep::Expired, "expired"),
            (OAuthPollStatus::Cancelled, OAuthLoginStep::Expired, "cancelled"),
        ] {
            let mut h = harness();
            start_pending(&mut h, "oauth_1");
            let timer = last_timeout(&h).0;
            h.host.borrow_mut().now = 5000;
            let poll_id = h.login.on_poll_timer(timer).unwrap();
            h.login.resolve_poll(poll_id, Ok(poll(status)));
            assert_eq!(h.login.step(), expected);
            assert_eq!(h.driver.borrow().settled.last(), Some(&(false, false)));
            let tracked = h.host.borrow().tracked.clone();
            assert_eq!(tracked.last().unwrap().1["error_class"], json!(error_class));
            assert_eq!(tracked.last().unwrap().1["duration_ms"], json!(5000));
        }
    }

    #[core::prelude::v1::test]
    fn three_consecutive_poll_failures_error_out() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let mut timer = last_timeout(&h).0;
        for _ in 0..2 {
            let poll_id = h.login.on_poll_timer(timer).unwrap();
            h.login.resolve_poll(poll_id, Ok(None));
            assert_eq!(h.login.step(), OAuthLoginStep::DeviceCode);
            assert!(!h.login.poll_error());
            timer = last_timeout(&h).0;
        }
        let poll_id = h.login.on_poll_timer(timer).unwrap();
        h.login.resolve_poll(poll_id, Ok(None));
        assert_eq!(h.login.step(), OAuthLoginStep::Error);
        assert!(h.login.poll_error());
        assert_eq!(h.driver.borrow().settled.last(), Some(&(false, true)));
    }

    #[core::prelude::v1::test]
    fn poll_rejection_counts_as_failure_and_logs() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let timer = last_timeout(&h).0;
        let poll_id = h.login.on_poll_timer(timer).unwrap();
        h.login.resolve_poll(poll_id, Err(json!("offline")));
        assert_eq!(
            h.host.borrow().warnings,
            vec![("[kimi-code] polling the OAuth login failed".to_string(), json!("offline"))]
        );
        assert_eq!(h.login.step(), OAuthLoginStep::DeviceCode);
        assert!(h.host.borrow().timeouts.len() >= 2, "the next poll is scheduled");
    }

    #[core::prelude::v1::test]
    fn cancel_while_waiting_cancels_once_and_logs_cancel_failure() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let cancel = h.login.cancel_flow().expect("the daemon cancel is issued");
        assert_eq!(h.host.borrow().cancels, vec![cancel]);
        assert_eq!(h.login.cancel_flow(), None);
        assert_eq!(h.host.borrow().cancels.len(), 1);
        assert_eq!(h.driver.borrow().settled.last(), Some(&(false, false)));
        let tracked = h.host.borrow().tracked.clone();
        assert_eq!(tracked.last().unwrap().1["stage"], json!("expired"));
        assert_eq!(tracked.last().unwrap().1["error_class"], json!("cancelled"));

        h.login.resolve_cancel(cancel, Err(json!("No SSH host is signing in")));
        assert_eq!(
            h.host.borrow().warnings,
            vec![(
                "[kimi-code] cancelling the OAuth login failed".to_string(),
                json!("No SSH host is signing in")
            )]
        );
    }

    #[core::prelude::v1::test]
    fn cancel_while_start_in_flight_cancels_pending_flow() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.cancel_flow();
        h.login.resolve_start(request, Ok(pending_start("oauth_1")));
        assert_eq!(h.host.borrow().cancels.len(), 1);
        assert_eq!(h.login.step(), OAuthLoginStep::Starting);
        assert!(h.login.flow().is_none());
        assert!(h.driver.borrow().opens.is_empty());
        assert!(h.host.borrow().polls.is_empty());
    }

    #[core::prelude::v1::test]
    fn dispose_while_start_in_flight_cancels_pending_flow() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.dispose();
        h.login.resolve_start(request, Ok(pending_start("oauth_1")));
        assert_eq!(h.host.borrow().cancels.len(), 1);
        assert!(h.host.borrow().polls.is_empty());
    }

    #[core::prelude::v1::test]
    fn dispose_in_success_keeps_success_delivery() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(authenticated_start()));
        let timer = last_timeout(&h).0;
        h.login.dispose();
        assert_eq!(h.driver.borrow().settled, vec![(true, false)]);
        h.login.on_success_timer(timer);
        assert_eq!(h.successes.get(), 1);
    }

    #[core::prelude::v1::test]
    fn cancel_in_success_is_ignored() {
        let mut h = harness();
        let request = h.login.start_flow(None);
        h.login.resolve_start(request, Ok(authenticated_start()));
        let timer = last_timeout(&h).0;
        assert_eq!(h.login.cancel_flow(), None);
        assert!(h.host.borrow().cancels.is_empty());
        assert_eq!(h.driver.borrow().settled, vec![(true, false)]);
        h.login.on_success_timer(timer);
        assert_eq!(h.successes.get(), 1);
    }

    #[core::prelude::v1::test]
    fn wake_polls_immediately_and_replaces_the_interval() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let first_timer = last_timeout(&h).0;
        h.wake.borrow().fire();
        assert_eq!(h.host.borrow().polls.len(), 1);
        let poll_id = h.host.borrow().polls[0];
        h.login.resolve_poll(poll_id, Ok(poll(OAuthPollStatus::Pending)));
        assert_eq!(h.login.on_poll_timer(first_timer), None, "the wake replaced the interval poll");
        assert_eq!(h.host.borrow().polls.len(), 1);
        let next_timer = last_timeout(&h).0;
        assert_ne!(next_timer, first_timer);
        assert!(h.login.on_poll_timer(next_timer).is_some());
        assert_eq!(h.host.borrow().polls.len(), 2);
    }

    #[core::prelude::v1::test]
    fn wake_dedupes_while_poll_in_flight() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        h.wake.borrow().fire();
        assert_eq!(h.host.borrow().polls.len(), 1);
        h.wake.borrow().fire();
        assert_eq!(h.host.borrow().polls.len(), 1);
        let poll_id = h.host.borrow().polls[0];
        h.login.resolve_poll(poll_id, Ok(poll(OAuthPollStatus::Pending)));
        h.wake.borrow().fire();
        assert_eq!(h.host.borrow().polls.len(), 2);
    }

    #[core::prelude::v1::test]
    fn wake_unsubscribes_on_terminal_state() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let timer = last_timeout(&h).0;
        let poll_id = h.login.on_poll_timer(timer).unwrap();
        h.login.resolve_poll(poll_id, Ok(poll(OAuthPollStatus::Authenticated)));
        assert_eq!(h.login.step(), OAuthLoginStep::Success);
        assert_eq!(h.wake.borrow().unsubscribes, 1);
        h.wake.borrow().fire();
        assert_eq!(h.host.borrow().polls.len(), 1);
    }

    /// A driver that fires the wake from inside `subscribe` still polls once.
    struct SynchronousWake;

    impl OAuthAuthWakeDriver for SynchronousWake {
        fn subscribe(&self, run: Arc<dyn Fn()>) -> Unsubscribe {
            run();
            Box::new(|| {})
        }
    }

    #[core::prelude::v1::test]
    fn wake_fired_during_subscribe_polls_after_the_subscription() {
        let host = Rc::new(RefCell::new(HostState::default()));
        let options = UseOAuthLoginFlowOptions {
            auth_wake: Some(Box::new(SynchronousWake)),
            ..Default::default()
        };
        let mut login = useOAuthLoginFlow(Box::new(FakeHost(host.clone())), options);
        let request = login.start_flow(None);
        login.resolve_start(request, Ok(pending_start("oauth_1")));
        assert_eq!(login.step(), OAuthLoginStep::DeviceCode);
        assert_eq!(host.borrow().polls.len(), 1);
    }

    #[core::prelude::v1::test]
    fn async_open_failure_marks_blocked_and_ignores_superseded_flow() {
        let mut h = harness();
        h.driver.borrow_mut().open_results.push(OpenUrlResult::Promise(1));
        start_pending(&mut h, "oauth_1");
        assert!(!h.login.auto_open_blocked());
        h.driver.borrow_mut().open_results.push(OpenUrlResult::Promise(2));
        let second = h.login.start_flow(None);
        h.login.resolve_start(second, Ok(pending_start("oauth_2")));
        assert_eq!(h.login.flow().unwrap().flowId, "oauth_2");
        h.login.resolve_open_url(1, false);
        assert!(!h.login.auto_open_blocked(), "the superseded flow is ignored");
        h.login.resolve_open_url(2, false);
        assert!(h.login.auto_open_blocked());
    }

    #[core::prelude::v1::test]
    fn boolean_open_failure_marks_blocked_immediately() {
        let mut h = harness();
        h.driver.borrow_mut().open_results.push(OpenUrlResult::Boolean(false));
        start_pending(&mut h, "oauth_1");
        assert_eq!(h.login.step(), OAuthLoginStep::DeviceCode);
        assert!(h.login.auto_open_blocked());
        assert_eq!(h.driver.borrow().opens[0].0, "https://example.com/device?code=ABCD");
        assert_eq!(h.driver.borrow().opens[0].1, "oauth_1");
    }

    #[core::prelude::v1::test]
    fn poll_settling_after_cancel_is_ignored() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let timer = last_timeout(&h).0;
        let poll_id = h.login.on_poll_timer(timer).unwrap();
        h.login.cancel_flow();
        h.login.resolve_poll(poll_id, Ok(poll(OAuthPollStatus::Authenticated)));
        assert_eq!(h.login.step(), OAuthLoginStep::DeviceCode);
        assert_eq!(h.successes.get(), 0);
        assert!(h.host.borrow().timeouts.len() == 1, "no follow-up poll is scheduled");
    }

    #[core::prelude::v1::test]
    fn counts_down_the_expiry_clock() {
        let mut h = harness();
        start_pending(&mut h, "oauth_1");
        let interval = last_interval(&h).0;
        h.login.on_countdown_tick(interval);
        h.login.on_countdown_tick(interval);
        assert_eq!(h.login.seconds_left(), 898.0);
        h.login.on_countdown_tick(interval + 1);
        assert_eq!(h.login.seconds_left(), 898.0, "a stale tick is ignored");
    }

    #[core::prelude::v1::test]
    fn converts_rejection_values_like_js_string() {
        assert_eq!(js_error_message(&json!({ "message": "boom" })), "boom");
        assert_eq!(js_error_message(&json!("plain")), "plain");
        assert_eq!(js_error_message(&json!(null)), "null");
        assert_eq!(js_error_message(&json!({})), "[object Object]");
        assert_eq!(js_error_message(&json!([1, null, "a"])), "1,,a");
        assert_eq!(js_error_message(&json!(true)), "true");
    }

    #[core::prelude::v1::test]
    fn clamps_non_positive_intervals() {
        assert_eq!(interval_ms(5.0), 5000);
        assert_eq!(interval_ms(0.5), 500);
        assert_eq!(interval_ms(0.0), 0);
        assert_eq!(interval_ms(-1.0), 0);
        assert_eq!(interval_ms(f64::NAN), 0);
    }

    #[core::prelude::v1::test]
    fn step_values_round_trip() {
        assert_eq!(O_AUTH_LOGIN_STEP_VALUES.len(), 6);
        for value in O_AUTH_LOGIN_STEP_VALUES {
            let step = OAuthLoginStep::parse(value).expect("the value parses");
            assert_eq!(step.as_str(), *value);
        }
        assert_eq!(OAuthLoginStep::parse("unknown"), None);
    }
}
