//! Port of `apps/desktop/src/main/browser/browser-wait.ts`.
//!
//! The TS implementation races an `observe()` polling loop against an
//! `AbortController`. This crate has no async runtime, so the polling loop is
//! synchronous and the browser/page/clock boundary is injected through
//! [`BrowserWaitHost`]. Abort and timeout reasons are preserved exactly, as is
//! the 100ms polling cap, stable-for timing, validation retry semantics, and
//! URL/script observation branches.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;

use super::read_cache::{BrowserErrorCode, BrowserReadError};
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserWaitEvidence, BrowserWaitResult, BROWSER_LOCAL_FILE_REFUSAL,
};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-wait.ts";
pub const TS_LINES: usize = 85;

pub const TS_FUNCTIONS: &[&str] = &["waitForBrowserCondition"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Request", "type"),
    ("BrowserWaitError", "class"),
    ("waitForBrowserCondition", "function"),
];

const INCONCLUSIVE_VALIDATION_CODE: &str = "BROWSER_UNAVAILABLE";
const EVIDENCE_MAX_CHARS: usize = 512;
const POLL_CAP_MS: f64 = 100.0;
const DEFAULT_TIMEOUT_MS: f64 = 10_000.0;

pub fn inspect_wait_condition(
    condition: &Value,
    texts: impl FnOnce() -> crate::apps::desktop::src::main::browser::browser_wait_script::BrowserTextSnapshotForWait,
    elements: impl FnOnce() -> (Vec<crate::apps::desktop::src::main::browser::browser_wait_script::WaitElement>, bool),
) -> crate::apps::desktop::src::main::browser::browser_wait_script::WaitInspection {
    crate::apps::desktop::src::main::browser::browser_wait_script::inspect_browser_condition(
        condition,
        texts,
        elements,
    )
}

/// Subset of `BrowserRunRequest` with `operation: 'page.wait_for'`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub timeout_ms: Option<f64>,
    pub stable_for_ms: Option<f64>,
    pub condition: Value,
}

pub type WaitRequest = Request;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserWaitError {
    pub last_observed: BrowserWaitEvidence,
}

impl BrowserWaitError {
    pub fn new(last_observed: BrowserWaitEvidence) -> Self {
        Self { last_observed }
    }

    pub fn code(&self) -> BrowserErrorCode {
        BrowserErrorCode::WaitTimeout
    }

    pub fn message(&self) -> &'static str {
        "Timed out waiting for the browser condition."
    }

    pub fn to_read_error(&self) -> BrowserReadError {
        BrowserReadError::new(self.code(), self.message())
    }

    pub fn into_read_error(self) -> BrowserReadError {
        BrowserReadError::new(BrowserErrorCode::WaitTimeout, self.message())
    }
}

impl std::fmt::Display for BrowserWaitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", BrowserErrorCode::WaitTimeout.as_str(), self.message())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserWaitValidationError {
    pub message: String,
    pub code: Option<String>,
    pub retryable: bool,
    pub is_error: bool,
}

impl BrowserWaitValidationError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
            retryable: false,
            is_error: true,
        }
    }

    pub fn error(
        message: impl Into<String>,
        code: Option<String>,
        retryable: bool,
    ) -> Self {
        Self {
            message: message.into(),
            code,
            retryable,
            is_error: true,
        }
    }

    pub fn non_error_text(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: None,
            retryable: false,
            is_error: false,
        }
    }

    pub fn is_inconclusive(&self) -> bool {
        self.is_error
            && self.retryable
            && self.code.as_deref() == Some(INCONCLUSIVE_VALIDATION_CODE)
    }
}

impl std::fmt::Display for BrowserWaitValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BrowserWaitValidationError {}

#[derive(Clone, Debug, PartialEq)]
pub enum BrowserWaitFailure {
    Read(BrowserReadError),
    Timeout(BrowserWaitError),
    Validation(BrowserWaitValidationError),
    Other(String),
}

impl BrowserWaitFailure {
    pub fn code(&self) -> Option<BrowserErrorCode> {
        match self {
            Self::Read(error) => Some(error.code),
            Self::Timeout(error) => Some(error.code()),
            Self::Validation(_) | Self::Other(_) => None,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Read(error) => error.message.clone(),
            Self::Timeout(error) => error.message().to_string(),
            Self::Validation(error) => error.message.clone(),
            Self::Other(message) => message.clone(),
        }
    }

    pub fn last_observed(&self) -> Option<&BrowserWaitEvidence> {
        match self {
            Self::Timeout(error) => Some(&error.last_observed),
            _ => None,
        }
    }
}

impl std::fmt::Display for BrowserWaitFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(error) => write!(f, "{}", error),
            Self::Timeout(error) => write!(f, "{}", error),
            Self::Validation(error) => write!(f, "{}", error),
            Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for BrowserWaitFailure {}

pub trait BrowserWaitAbortSignal {
    fn aborted(&self) -> bool;
    fn add_abort_listener(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()>;
}

struct WaitAbortSignalInner {
    aborted: bool,
    listeners: Vec<(u64, Rc<dyn Fn()>)>,
    next_id: u64,
}

/// Concrete AbortSignal equivalent used by callers/tests.
#[derive(Clone)]
pub struct WaitAbortSignal {
    inner: Rc<RefCell<WaitAbortSignalInner>>,
}

impl Default for WaitAbortSignal {
    fn default() -> Self {
        Self::new()
    }
}

impl WaitAbortSignal {
    pub fn new() -> Self {
        Self {
            inner: Rc::new(RefCell::new(WaitAbortSignalInner {
                aborted: false,
                listeners: Vec::new(),
                next_id: 0,
            })),
        }
    }

    pub fn abort(&self) {
        let listeners = {
            let mut inner = self.inner.borrow_mut();
            if inner.aborted {
                return;
            }
            inner.aborted = true;
            std::mem::take(&mut inner.listeners)
        };
        for (_, listener) in listeners {
            listener();
        }
    }
}

impl BrowserWaitAbortSignal for WaitAbortSignal {
    fn aborted(&self) -> bool {
        self.inner.borrow().aborted
    }

    fn add_abort_listener(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()> {
        if self.aborted() {
            listener();
            return Box::new(|| {});
        }
        let id = {
            let mut inner = self.inner.borrow_mut();
            let id = inner.next_id;
            inner.next_id += 1;
            inner.listeners.push((id, listener));
            id
        };
        let inner = self.inner.clone();
        Box::new(move || {
            let mut state = inner.borrow_mut();
            if let Some(index) = state.listeners.iter().position(|(item, _)| *item == id) {
                state.listeners.remove(index);
            }
        })
    }
}

#[derive(Clone)]
struct WaitAbortController {
    state: Rc<RefCell<WaitAbortControllerState>>,
}

#[derive(Default)]
struct WaitAbortControllerState {
    aborted: bool,
    reason: Option<BrowserWaitFailure>,
    listeners: Vec<(u64, Rc<dyn Fn()>)>,
    next_id: u64,
}

impl WaitAbortController {
    fn new() -> Self {
        Self {
            state: Rc::new(RefCell::new(WaitAbortControllerState::default())),
        }
    }

    fn aborted(&self) -> bool {
        self.state.borrow().aborted
    }

    fn reason(&self) -> Option<BrowserWaitFailure> {
        self.state.borrow().reason.clone()
    }

    fn abort(&self, reason: BrowserWaitFailure) {
        let listeners = {
            let mut state = self.state.borrow_mut();
            if state.aborted {
                return;
            }
            state.aborted = true;
            state.reason = Some(reason);
            std::mem::take(&mut state.listeners)
        };
        for (_, listener) in listeners {
            listener();
        }
    }
}

impl BrowserWaitAbortSignal for WaitAbortController {
    fn aborted(&self) -> bool {
        WaitAbortController::aborted(self)
    }

    fn add_abort_listener(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()> {
        if self.aborted() {
            listener();
            return Box::new(|| {});
        }
        let id = {
            let mut state = self.state.borrow_mut();
            let id = state.next_id;
            state.next_id += 1;
            state.listeners.push((id, listener));
            id
        };
        let state = self.state.clone();
        Box::new(move || {
            let mut current = state.borrow_mut();
            if let Some(index) = current.listeners.iter().position(|(item, _)| *item == id) {
                current.listeners.remove(index);
            }
        })
    }
}

fn check_aborted(controller: &WaitAbortController) -> Result<(), BrowserWaitFailure> {
    if controller.aborted() {
        Err(controller
            .reason()
            .unwrap_or_else(|| {
                BrowserWaitFailure::Read(BrowserReadError::new(
                    BrowserErrorCode::OperationAborted,
                    "Browser wait was aborted.",
                ))
            }))
    } else {
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserWaitPage {
    pub page_id: u64,
    pub generation: u64,
    pub local_file: bool,
    pub url: String,
}

impl BrowserWaitPage {
    fn same_document(&self, other: &Self) -> bool {
        self.page_id == other.page_id && self.generation == other.generation
    }
}

pub type BrowserWaitInspectionResult = Result<(bool, BrowserWaitEvidence), BrowserWaitFailure>;

/// Browser surface used by `waitForBrowserCondition`.
///
/// `delay` receives the external abort signal and the absolute deadline so an
/// implementation can return early when either fires; tests drive `now_ms`
/// directly.
pub trait BrowserWaitHost {
    fn get_page(&mut self, browser_id: &str) -> Option<BrowserWaitPage>;
    fn inspect_condition(
        &mut self,
        browser_id: &str,
        page: &BrowserWaitPage,
        condition: &Value,
    ) -> BrowserWaitInspectionResult;
    fn now_ms(&mut self) -> f64;
    fn delay(
        &mut self,
        delay_ms: f64,
        external: Option<&dyn BrowserWaitAbortSignal>,
        deadline_ms: f64,
    );
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserWaitHost {
    pub pages: std::collections::BTreeMap<String, BrowserWaitPage>,
}

impl BrowserWaitHost for DesktopBrowserWaitHost {
    fn get_page(&mut self, browser_id: &str) -> Option<BrowserWaitPage> {
        self.pages.get(browser_id).cloned()
    }
    fn inspect_condition(
        &mut self,
        browser_id: &str,
        _page: &BrowserWaitPage,
        _condition: &Value,
    ) -> BrowserWaitInspectionResult {
        Err(BrowserWaitFailure::Other(format!(
            "browser wait inspection for '{}' requires live page DOM",
            browser_id
        )))
    }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn delay(
        &mut self,
        delay_ms: f64,
        external: Option<&dyn BrowserWaitAbortSignal>,
        deadline_ms: f64,
    ) {
        let now = self.now_ms();
        let remaining = (deadline_ms - now).max(0.0);
        let target_ms = delay_ms.max(0.0).min(remaining);
        let step_ms = 20.0_f64;
        let mut waited = 0.0_f64;
        while waited < target_ms {
            if external.is_some_and(|sig| sig.aborted()) {
                return;
            }
            let chunk = (target_ms - waited).min(step_ms);
            std::thread::sleep(std::time::Duration::from_secs_f64(chunk / 1000.0));
            waited += chunk;
        }
    }
}

pub type BrowserWaitValidator =
    Rc<dyn Fn(&dyn BrowserWaitAbortSignal) -> Result<(), BrowserWaitValidationError>>;

fn condition_kind(condition: &Value) -> Value {
    condition
        .get("kind")
        .cloned()
        .unwrap_or_else(|| Value::String(String::new()))
}

fn js_slice_prefix(text: &str, max_chars: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(max_chars).collect();
    String::from_utf16_lossy(&units)
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn wait_for_browser_condition(
    host: &mut dyn BrowserWaitHost,
    browser_id: &str,
    request: &Request,
    signal: Option<&dyn BrowserWaitAbortSignal>,
    validate: Option<BrowserWaitValidator>,
) -> Result<BrowserWaitResult, BrowserWaitFailure> {
    let timeout = request.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS);
    let stable_for = request.stable_for_ms.unwrap_or(0.0);
    if stable_for > timeout {
        return Err(BrowserWaitFailure::Read(BrowserReadError::new(
            BrowserErrorCode::InvalidRequest,
            "stableForMs cannot exceed timeoutMs.",
        )));
    }

    let start = host.now_ms();
    let deadline = start + timeout;
    let controller = WaitAbortController::new();
    let mut evidence = BrowserWaitEvidence {
        kind: condition_kind(&request.condition),
        value: "Not observed yet.".to_string(),
        count: None,
        scanTruncated: None,
    };

    let on_abort: Rc<dyn Fn()> = {
        let controller = controller.clone();
        Rc::new(move || {
            controller.abort(BrowserWaitFailure::Read(BrowserReadError::new(
                BrowserErrorCode::OperationAborted,
                "Browser wait was aborted.",
            )));
        })
    };
    let unsubscribe = match signal {
        Some(external) => {
            if external.aborted() {
                on_abort();
                None
            } else {
                Some(external.add_abort_listener(on_abort))
            }
        }
        None => None,
    };

    let outcome = (|| -> Result<BrowserWaitResult, BrowserWaitFailure> {
        check_aborted(&controller)?;
        let mut since: Option<f64> = None;
        loop {
            check_aborted(&controller)?;
            let mut observable = true;
            if let Some(validator) = &validate {
                match validator(&controller) {
                    Ok(()) => {}
                    Err(error) => {
                        if error.is_inconclusive() {
                            observable = false;
                        } else {
                            return Err(BrowserWaitFailure::Validation(error));
                        }
                    }
                }
            }
            check_aborted(&controller)?;

            let mut matched = false;
            if observable {
                let page = host.get_page(browser_id);
                if let Some(page) = &page {
                    if page.local_file {
                        return Err(BrowserWaitFailure::Read(BrowserReadError::new(
                            BrowserErrorCode::LocalFilePage,
                            BROWSER_LOCAL_FILE_REFUSAL,
                        )));
                    }
                }
                match &page {
                    None => {
                        evidence = BrowserWaitEvidence {
                            kind: condition_kind(&request.condition),
                            value: "Page is unavailable.".to_string(),
                            count: None,
                            scanTruncated: None,
                        };
                    }
                    Some(page) if request.condition.get("kind").and_then(Value::as_str) == Some("url") => {
                        let url = page.url.clone();
                        let wanted = request
                            .condition
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let exact = request
                            .condition
                            .get("match")
                            .and_then(Value::as_str)
                            == Some("exact");
                        matched = if exact { url == wanted } else { url.starts_with(wanted) };
                        evidence = BrowserWaitEvidence {
                            kind: Value::String("url".to_string()),
                            value: js_slice_prefix(&url, EVIDENCE_MAX_CHARS),
                            count: None,
                            scanTruncated: None,
                        };
                    }
                    Some(page) => {
                        match host.inspect_condition(browser_id, page, &request.condition) {
                            Ok((result_matched, result_evidence)) => {
                                let current = host.get_page(browser_id);
                                if current
                                    .as_ref()
                                    .is_some_and(|current| current.same_document(page))
                                {
                                    matched = result_matched;
                                    evidence = result_evidence;
                                } else {
                                    evidence = BrowserWaitEvidence {
                                        kind: condition_kind(&request.condition),
                                        value: "Document changed during observation.".to_string(),
                                        count: None,
                                        scanTruncated: None,
                                    };
                                }
                            }
                            Err(error) => {
                                let current = host.get_page(browser_id);
                                if current
                                    .as_ref()
                                    .is_some_and(|current| current.same_document(page))
                                    && !error.to_string().contains("PAGE_NOT_READY:")
                                {
                                    return Err(error);
                                }
                                evidence = BrowserWaitEvidence {
                                    kind: condition_kind(&request.condition),
                                    value: "Document changed during observation.".to_string(),
                                    count: None,
                                    scanTruncated: None,
                                };
                            }
                        }
                    }
                }
            }
            check_aborted(&controller)?;
            let now = host.now_ms();
            since = if matched { Some(since.unwrap_or(now)) } else { None };
            if let Some(since_time) = since {
                if now - since_time >= stable_for {
                    return Ok(BrowserWaitResult {
                        matched: Value::Bool(true),
                        elapsedMs: js_round(now - start),
                        evidence,
                    });
                }
            }
            let delay_ms = if timeout.is_nan() {
                0.0
            } else {
                POLL_CAP_MS.min(timeout).max(0.0)
            };
            host.delay(delay_ms, signal, deadline);
            if !controller.aborted() && host.now_ms() >= deadline {
                controller.abort(BrowserWaitFailure::Timeout(BrowserWaitError::new(
                    evidence.clone(),
                )));
            }
            check_aborted(&controller)?;
        }
    })();

    if let Some(unsubscribe) = unsubscribe {
        unsubscribe();
    }
    controller.abort(BrowserWaitFailure::Read(BrowserReadError::new(
        BrowserErrorCode::OperationAborted,
        "Browser wait finished.",
    )));
    outcome
}

fn is_inconclusive_validation(retryable: bool, code: &str) -> bool {
    retryable && code == INCONCLUSIVE_VALIDATION_CODE
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct FakeHost {
        now: f64,
        page: Option<BrowserWaitPage>,
        inspect_results: VecDeque<BrowserWaitInspectionResult>,
        page_after_inspect: VecDeque<BrowserWaitPage>,
        delays: Vec<f64>,
        abort_on_delay: Option<WaitAbortSignal>,
    }

    impl FakeHost {
        fn new(page: Option<BrowserWaitPage>) -> Self {
            Self {
                now: 0.0,
                page,
                inspect_results: VecDeque::new(),
                page_after_inspect: VecDeque::new(),
                delays: Vec::new(),
                abort_on_delay: None,
            }
        }
    }

    impl BrowserWaitHost for FakeHost {
        fn get_page(&mut self, _browser_id: &str) -> Option<BrowserWaitPage> {
            self.page.clone()
        }

        fn inspect_condition(
            &mut self,
            _browser_id: &str,
            _page: &BrowserWaitPage,
            _condition: &Value,
        ) -> BrowserWaitInspectionResult {
            let result = self
                .inspect_results
                .pop_front()
                .unwrap_or_else(|| Ok((false, BrowserWaitEvidence::default())));
            if let Some(next_page) = self.page_after_inspect.pop_front() {
                self.page = Some(next_page);
            }
            result
        }

        fn now_ms(&mut self) -> f64 {
            self.now
        }

        fn delay(
            &mut self,
            delay_ms: f64,
            external: Option<&dyn BrowserWaitAbortSignal>,
            deadline_ms: f64,
        ) {
            self.delays.push(delay_ms);
            if let Some(signal) = self.abort_on_delay.take() {
                signal.abort();
            }
            let external_aborted = external.map(|signal| signal.aborted()).unwrap_or(false);
            if !external_aborted {
                self.now = (self.now + delay_ms).min(deadline_ms.max(self.now + 0.0));
                if delay_ms == 0.0 && self.now < deadline_ms {
                    self.now = deadline_ms;
                }
            }
        }
    }

    fn page(url: &str) -> BrowserWaitPage {
        BrowserWaitPage {
            page_id: 1,
            generation: 1,
            local_file: false,
            url: url.to_string(),
        }
    }

    fn evidence(kind: &str, value: &str) -> BrowserWaitEvidence {
        BrowserWaitEvidence {
            kind: Value::String(kind.to_string()),
            value: value.to_string(),
            count: Some(0.0),
            scanTruncated: Some(false),
        }
    }

    #[core::prelude::v1::test]
    fn rejects_stable_for_longer_than_timeout_and_matches_url() {
        let mut host = FakeHost::new(Some(page("https://example.com/path")));
        let request = Request {
            timeout_ms: Some(500.0),
            stable_for_ms: Some(600.0),
            condition: serde_json::json!({"kind": "url", "value": "https://example.com", "match": "prefix"}),
        };
        let error = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap_err();
        assert_eq!(error.code(), Some(BrowserErrorCode::InvalidRequest));
        assert_eq!(error.message(), "stableForMs cannot exceed timeoutMs.");
        assert!(host.delays.is_empty());

        let request = Request {
            timeout_ms: Some(500.0),
            stable_for_ms: Some(0.0),
            condition: serde_json::json!({"kind": "url", "value": "https://example.com", "match": "prefix"}),
        };
        let result = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap();
        assert_eq!(result.matched, Value::Bool(true));
        assert_eq!(result.elapsedMs, 0.0);
        assert_eq!(result.evidence.kind, Value::String("url".to_string()));
        assert_eq!(result.evidence.value, "https://example.com/path");

        let request = Request {
            timeout_ms: Some(500.0),
            stable_for_ms: Some(0.0),
            condition: serde_json::json!({"kind": "url", "value": "https://example.com/path", "match": "exact"}),
        };
        assert!(wait_for_browser_condition(&mut host, "b1", &request, None, None).is_ok());
    }

    #[core::prelude::v1::test]
    fn waits_for_stable_for_duration_and_rounds_elapsed() {
        let mut host = FakeHost::new(Some(page("https://ok")));
        let request = Request {
            timeout_ms: Some(1000.0),
            stable_for_ms: Some(150.0),
            condition: serde_json::json!({"kind": "url", "value": "https://ok"}),
        };
        let result = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap();
        assert_eq!(result.elapsedMs, 200.0);
        assert_eq!(host.delays, vec![100.0, 100.0]);
    }

    #[core::prelude::v1::test]
    fn times_out_with_last_observed_evidence_and_aborts_external_signal() {
        let mut host = FakeHost::new(None);
        let request = Request {
            timeout_ms: Some(250.0),
            stable_for_ms: Some(0.0),
            condition: serde_json::json!({"kind": "text", "text": "hello"}),
        };
        let error = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap_err();
        match &error {
            BrowserWaitFailure::Timeout(timeout) => {
                assert_eq!(timeout.code(), BrowserErrorCode::WaitTimeout);
                assert_eq!(timeout.message(), "Timed out waiting for the browser condition.");
                assert_eq!(timeout.last_observed.kind, Value::String("text".to_string()));
                assert_eq!(timeout.last_observed.value, "Page is unavailable.");
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(host.delays, vec![100.0, 100.0, 100.0]);

        let signal = WaitAbortSignal::new();
        signal.abort();
        let mut host = FakeHost::new(Some(page("https://ok")));
        let request = Request {
            timeout_ms: Some(100.0),
            stable_for_ms: None,
            condition: serde_json::json!({"kind": "url", "value": "https://ok"}),
        };
        let error =
            wait_for_browser_condition(&mut host, "b1", &request, Some(&signal), None).unwrap_err();
        assert_eq!(error.code(), Some(BrowserErrorCode::OperationAborted));
        assert_eq!(error.message(), "Browser wait was aborted.");

        let signal = WaitAbortSignal::new();
        let mut host = FakeHost::new(Some(page("https://other")));
        host.abort_on_delay = Some(signal.clone());
        let request = Request {
            timeout_ms: Some(1000.0),
            stable_for_ms: None,
            condition: serde_json::json!({"kind": "url", "value": "https://ok"}),
        };
        let error =
            wait_for_browser_condition(&mut host, "b1", &request, Some(&signal), None).unwrap_err();
        assert_eq!(error.code(), Some(BrowserErrorCode::OperationAborted));
    }

    #[core::prelude::v1::test]
    fn refuses_local_file_pages_and_retries_inconclusive_validation() {
        let mut local = page("file:///secret");
        local.local_file = true;
        let mut host = FakeHost::new(Some(local));
        let request = Request {
            timeout_ms: Some(1000.0),
            stable_for_ms: None,
            condition: serde_json::json!({"kind": "text", "text": "x"}),
        };
        let error = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap_err();
        assert_eq!(error.code(), Some(BrowserErrorCode::LocalFilePage));
        assert_eq!(error.message(), BROWSER_LOCAL_FILE_REFUSAL);

        let mut host = FakeHost::new(Some(page("https://ok")));
        host.inspect_results
            .push_back(Ok((true, evidence("text", "Found"))));
        let calls = Rc::new(RefCell::new(0));
        let calls_validate = calls.clone();
        let validate: BrowserWaitValidator = Rc::new(move |signal| {
            assert!(!signal.aborted());
            let mut count = calls_validate.borrow_mut();
            *count += 1;
            if *count == 1 {
                Err(BrowserWaitValidationError::error(
                    "navigation pending",
                    Some("BROWSER_UNAVAILABLE".to_string()),
                    true,
                ))
            } else {
                Ok(())
            }
        });
        let request = Request {
            timeout_ms: Some(1000.0),
            stable_for_ms: None,
            condition: serde_json::json!({"kind": "text", "text": "x"}),
        };
        let result =
            wait_for_browser_condition(&mut host, "b1", &request, None, Some(validate)).unwrap();
        assert_eq!(*calls.borrow(), 2);
        assert_eq!(result.evidence.value, "Found");
        assert_eq!(host.delays, vec![100.0]);

        let mut host = FakeHost::new(Some(page("https://ok")));
        let validate: BrowserWaitValidator = Rc::new(|_| {
            Err(BrowserWaitValidationError::new("validation exploded"))
        });
        let error =
            wait_for_browser_condition(&mut host, "b1", &request, None, Some(validate)).unwrap_err();
        match error {
            BrowserWaitFailure::Validation(error) => {
                assert_eq!(error.message, "validation exploded");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[core::prelude::v1::test]
    fn handles_document_change_and_page_not_ready_errors() {
        let mut host = FakeHost::new(Some(page("https://ok")));
        host.inspect_results
            .push_back(Ok((true, evidence("locator", "first"))));
        let mut changed = page("https://ok");
        changed.generation = 2;
        host.page_after_inspect.push_back(changed);
        host.inspect_results
            .push_back(Ok((true, evidence("locator", "second"))));
        let request = Request {
            timeout_ms: Some(1000.0),
            stable_for_ms: None,
            condition: serde_json::json!({"kind": "locator", "locator": {"role": "button", "name": "Go"}}),
        };
        let result = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap();
        assert_eq!(result.evidence.value, "second");
        assert_eq!(host.delays, vec![100.0]);

        let mut host = FakeHost::new(Some(page("https://ok")));
        host.inspect_results.push_back(Err(BrowserWaitFailure::Read(
            BrowserReadError::new(BrowserErrorCode::PageNotReady, "still loading"),
        )));
        host.inspect_results
            .push_back(Ok((true, evidence("locator", "recovered"))));
        let result = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap();
        assert_eq!(result.evidence.value, "recovered");

        let mut host = FakeHost::new(Some(page("https://ok")));
        host.inspect_results
            .push_back(Err(BrowserWaitFailure::Other("kaboom".to_string())));
        let error = wait_for_browser_condition(&mut host, "b1", &request, None, None).unwrap_err();
        match error {
            BrowserWaitFailure::Other(message) => assert_eq!(message, "kaboom"),
            other => panic!("unexpected {other:?}"),
        }
    }
}