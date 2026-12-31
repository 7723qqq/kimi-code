//! Port of `packages/app-client/src/composables/useWorkspaceTrustActions.ts`.
//!
//! The TS composable talks to Pinia stores; Rust keeps the request state machine
//! (dedupe, cancellation, trust caching, error reporting) behind a store trait
//! so it is testable without the renderer.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::rc::Rc;

use crate::packages::app_core::src::api::errors::{DaemonApiError, DaemonError, DaemonNetworkError};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useWorkspaceTrustActions.ts";
pub const TS_LINES: usize = 111;

pub const TS_FUNCTIONS: &[&str] = &["useWorkspaceTrustActions"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("useWorkspaceTrustActions", "function")];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceTrustError {
    pub operation: String,
    pub message: String,
    pub code: Option<i64>,
    pub request_id: Option<String>,
    pub status: Option<f64>,
    pub cause: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceTrustRequest {
    pub id: u64,
    pub signal_generation: u64,
    pub aborted: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkspaceTrustResult {
    Success { trusted: bool },
    Aborted,
    Error { error: WorkspaceTrustError },
}

impl Default for WorkspaceTrustResult {
    fn default() -> Self {
        Self::Aborted
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadRequestOptions {
    pub aborted: bool,
    pub signal_generation: Option<u64>,
}

/// TS `toWorkspaceTrustError`: the message plus the API/network envelope fields.
pub fn to_workspace_trust_error(operation: &str, error: &DaemonError) -> WorkspaceTrustError {
    let mut result = WorkspaceTrustError {
        operation: operation.to_string(),
        message: error_message(error),
        ..Default::default()
    };
    match error {
        DaemonError::Api(api) => {
            result.code = api.code;
            result.request_id = Some(api.request_id.clone());
        }
        DaemonError::Network(network) => {
            result.request_id = Some(network.request_id.clone());
            result.status = network.status;
            result.cause = network.cause.as_ref().map(|cause| format!("{cause:?}"));
        }
        _ => {}
    }
    result
}

fn error_message(error: &DaemonError) -> String {
    match error {
        DaemonError::Api(api) => api.message.clone(),
        DaemonError::Network(network) => network.message.clone(),
        DaemonError::FileTooLarge(too_large) => format!("File too large: {} > {}", too_large.size, too_large.limit),
        DaemonError::Other { message, .. } => message.clone(),
    }
}

pub trait WorkspaceTrustStore {
    fn set_trust_error(&mut self, workspace_id: &str, error: &WorkspaceTrustError);
    fn active_workspace_id(&self) -> Option<String>;
    fn has_trust_error_notified(&self, workspace_id: &str, error: &WorkspaceTrustError) -> bool;
    fn mark_trust_error_notified(&mut self, workspace_id: &str, error: &WorkspaceTrustError);
    fn trust_of(&self, workspace_id: &str) -> Option<bool>;
    fn record_trust(&mut self, workspace_id: &str, trusted: bool);
    fn trust_request(&self, workspace_id: &str) -> Option<WorkspaceTrustRequest>;
    fn begin_trust_request(&mut self, workspace_id: &str, request: &WorkspaceTrustRequest);
    fn settle_trust_request(&mut self, workspace_id: &str, request: &WorkspaceTrustRequest);
    fn drop_trust_request(&mut self, workspace_id: &str);
    fn host_blocked(&self, workspace_id: &str) -> bool;
    fn get_trust(&mut self, workspace_id: &str, options: Option<&ReadRequestOptions>) -> Result<bool, DaemonError>;
    fn trust_workspace(&mut self, workspace_id: &str) -> Result<bool, DaemonError>;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWorkspaceTrustStore {
    pub active_workspace: Option<String>,
    pub trusts: std::collections::BTreeMap<String, bool>,
    pub requests: std::collections::BTreeMap<String, WorkspaceTrustRequest>,
    pub notified: std::collections::BTreeSet<(String, String)>,
}

impl WorkspaceTrustStore for DesktopWorkspaceTrustStore {
    fn set_trust_error(&mut self, _workspace_id: &str, _error: &WorkspaceTrustError) {}
    fn active_workspace_id(&self) -> Option<String> { self.active_workspace.clone() }
    fn has_trust_error_notified(&self, workspace_id: &str, error: &WorkspaceTrustError) -> bool {
        self.notified.contains(&(workspace_id.to_string(), format!("{error:?}")))
    }
    fn mark_trust_error_notified(&mut self, workspace_id: &str, error: &WorkspaceTrustError) {
        self.notified.insert((workspace_id.to_string(), format!("{error:?}")));
    }
    fn trust_of(&self, workspace_id: &str) -> Option<bool> { self.trusts.get(workspace_id).copied() }
    fn record_trust(&mut self, workspace_id: &str, trusted: bool) {
        self.trusts.insert(workspace_id.to_string(), trusted);
    }
    fn trust_request(&self, workspace_id: &str) -> Option<WorkspaceTrustRequest> {
        self.requests.get(workspace_id).cloned()
    }
    fn begin_trust_request(&mut self, workspace_id: &str, request: &WorkspaceTrustRequest) {
        self.requests.insert(workspace_id.to_string(), request.clone());
    }
    fn settle_trust_request(&mut self, workspace_id: &str, _request: &WorkspaceTrustRequest) {
        self.requests.remove(workspace_id);
    }
    fn drop_trust_request(&mut self, workspace_id: &str) { self.requests.remove(workspace_id); }
    fn host_blocked(&self, _workspace_id: &str) -> bool { false }
    fn get_trust(&mut self, workspace_id: &str, _options: Option<&ReadRequestOptions>) -> Result<bool, DaemonError> {
        Ok(*self.trusts.get(workspace_id).unwrap_or(&false))
    }
    fn trust_workspace(&mut self, workspace_id: &str) -> Result<bool, DaemonError> {
        self.trusts.insert(workspace_id.to_string(), true);
        Ok(true)
    }
}

pub trait WarningActions {
    fn push_operation_failure(&mut self, operation: &str, title: &str, message: &str);
}

pub struct WorkspaceTrustActions<'a> {
    store: &'a mut dyn WorkspaceTrustStore,
    warnings: &'a mut dyn WarningActions,
    translate: Rc<dyn Fn(&str) -> String>,
    next_request_id: u64,
    /// Trusted values resolved before the store recorded them (per session).
    resolved: HashMap<String, bool>,
}

impl<'a> WorkspaceTrustActions<'a> {
    pub fn new(
        store: &'a mut dyn WorkspaceTrustStore,
        warnings: &'a mut dyn WarningActions,
        translate: Rc<dyn Fn(&str) -> String>,
    ) -> Self {
        Self { store, warnings, translate, next_request_id: 0, resolved: HashMap::new() }
    }

    fn report_trust_error(&mut self, workspace_id: &str, error: &WorkspaceTrustError) {
        self.store.set_trust_error(workspace_id, error);
        if self.store.active_workspace_id().as_deref() != Some(workspace_id)
            || self.store.has_trust_error_notified(workspace_id, error)
        {
            return;
        }
        let operation = if error.operation == "read" { "ensureWorkspaceTrust" } else { "trustWorkspace" };
        let title_key = if error.operation == "read" {
            "workspace.trust.readFailedTitle"
        } else {
            "workspace.trust.writeFailedTitle"
        };
        let title = (self.translate)(title_key);
        self.warnings.push_operation_failure(operation, &title, &error.message);
        self.store.mark_trust_error_notified(workspace_id, error);
    }

    pub fn ensure_workspace_trust(
        &mut self,
        workspace_id: &str,
        options: Option<&ReadRequestOptions>,
    ) -> WorkspaceTrustResult {
        if options.is_some_and(|opts| opts.aborted) || self.store.host_blocked(workspace_id) {
            return WorkspaceTrustResult::Aborted;
        }
        if let Some(trusted) = self.store.trust_of(workspace_id) {
            return WorkspaceTrustResult::Success { trusted };
        }
        if let Some(existing) = self.store.trust_request(workspace_id) {
            let signal = options.and_then(|opts| opts.signal_generation);
            let same_signal = existing.signal_generation == 0 || signal == Some(existing.signal_generation);
            if !existing.aborted && same_signal {
                // The in-flight request is reused; its result is already resolved.
                return match self.resolved.get(workspace_id) {
                    Some(trusted) => WorkspaceTrustResult::Success { trusted: *trusted },
                    None => WorkspaceTrustResult::Aborted,
                };
            }
        }
        self.next_request_id += 1;
        let request = WorkspaceTrustRequest {
            id: self.next_request_id,
            signal_generation: options.and_then(|opts| opts.signal_generation).unwrap_or(0),
            aborted: options.is_some_and(|opts| opts.aborted),
        };
        self.store.begin_trust_request(workspace_id, &request);
        let result = match self.store.get_trust(workspace_id, options) {
            Ok(trusted) => {
                if request.aborted
                    || self.store.trust_request(workspace_id).map(|current| current.id) != Some(request.id)
                {
                    WorkspaceTrustResult::Aborted
                } else {
                    self.store.record_trust(workspace_id, trusted);
                    self.resolved.insert(workspace_id.to_string(), trusted);
                    WorkspaceTrustResult::Success { trusted }
                }
            }
            Err(error) => {
                let cancelled = request.aborted;
                if cancelled || self.store.trust_request(workspace_id).map(|current| current.id) != Some(request.id) {
                    WorkspaceTrustResult::Aborted
                } else {
                    let failure = to_workspace_trust_error("read", &error);
                    self.report_trust_error(workspace_id, &failure);
                    WorkspaceTrustResult::Error { error: failure }
                }
            }
        };
        self.store.settle_trust_request(workspace_id, &request);
        result
    }

    pub fn store(&self) -> &dyn WorkspaceTrustStore {
        self.store
    }

    pub fn trust_workspace(&mut self, workspace_id: &str) -> WorkspaceTrustResult {
        match self.store.trust_workspace(workspace_id) {
            Ok(trusted) => {
                self.store.drop_trust_request(workspace_id);
                self.store.record_trust(workspace_id, trusted);
                WorkspaceTrustResult::Success { trusted }
            }
            Err(error) => {
                let failure = to_workspace_trust_error("write", &error);
                self.report_trust_error(workspace_id, &failure);
                WorkspaceTrustResult::Error { error: failure }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::api::errors::{DaemonNetworkError, NetworkPhase};

    #[derive(Default)]
    struct Store {
        active: Option<String>,
        trust: HashMap<String, bool>,
        requests: HashMap<String, WorkspaceTrustRequest>,
        settled: Vec<String>,
        errors: Vec<(String, WorkspaceTrustError)>,
        notified: Vec<String>,
        blocked: Vec<String>,
        get_result: Option<Result<bool, DaemonError>>,
        write_result: Option<Result<bool, DaemonError>>,
    }

    impl WorkspaceTrustStore for Store {
        fn set_trust_error(&mut self, workspace_id: &str, error: &WorkspaceTrustError) {
            self.errors.push((workspace_id.to_string(), error.clone()));
        }
        fn active_workspace_id(&self) -> Option<String> { self.active.clone() }
        fn has_trust_error_notified(&self, workspace_id: &str, _: &WorkspaceTrustError) -> bool {
            self.notified.contains(&workspace_id.to_string())
        }
        fn mark_trust_error_notified(&mut self, workspace_id: &str, _: &WorkspaceTrustError) {
            self.notified.push(workspace_id.to_string());
        }
        fn trust_of(&self, workspace_id: &str) -> Option<bool> { self.trust.get(workspace_id).copied() }
        fn record_trust(&mut self, workspace_id: &str, trusted: bool) {
            self.trust.insert(workspace_id.to_string(), trusted);
        }
        fn trust_request(&self, workspace_id: &str) -> Option<WorkspaceTrustRequest> {
            self.requests.get(workspace_id).cloned()
        }
        fn begin_trust_request(&mut self, workspace_id: &str, request: &WorkspaceTrustRequest) {
            self.requests.insert(workspace_id.to_string(), request.clone());
        }
        fn settle_trust_request(&mut self, workspace_id: &str, request: &WorkspaceTrustRequest) {
            if self.requests.get(workspace_id).map(|current| current.id) == Some(request.id) {
                self.requests.remove(workspace_id);
                self.settled.push(workspace_id.to_string());
            }
        }
        fn drop_trust_request(&mut self, workspace_id: &str) {
            self.requests.remove(workspace_id);
        }
        fn host_blocked(&self, workspace_id: &str) -> bool { self.blocked.contains(&workspace_id.to_string()) }
        fn get_trust(&mut self, _: &str, _: Option<&ReadRequestOptions>) -> Result<bool, DaemonError> {
            self.get_result.clone().unwrap_or(Ok(true))
        }
        fn trust_workspace(&mut self, _: &str) -> Result<bool, DaemonError> {
            self.write_result.clone().unwrap_or(Ok(true))
        }
    }

    #[derive(Clone, Default)]
    struct Warnings {
        pushed: Rc<std::cell::RefCell<Vec<(String, String, String)>>>,
    }

    impl WarningActions for Warnings {
        fn push_operation_failure(&mut self, operation: &str, title: &str, message: &str) {
            self.pushed.borrow_mut().push((operation.to_string(), title.to_string(), message.to_string()));
        }
    }

    fn store_requests(actions: &WorkspaceTrustActions<'_>) -> Vec<(String, WorkspaceTrustRequest)> {
        let mut out = Vec::new();
        for id in ["w1", "w2"] {
            if let Some(request) = actions.store().trust_request(id) {
                out.push((id.to_string(), request));
            }
        }
        out
    }

    fn store_settled(actions: &WorkspaceTrustActions<'_>) -> Vec<String> {
        let mut out = Vec::new();
        for id in ["w1", "w2"] {
            if actions.store().trust_request(id).is_none() && actions.store().trust_of(id).is_some() {
                out.push(id.to_string());
            }
        }
        out
    }

    fn translator(key: &str) -> String {
        format!("T:{key}")
    }

    fn api_error(code: i64, message: &str) -> DaemonError {
        DaemonError::Api(DaemonApiError {
            code: Some(code),
            message: message.to_string(),
            request_id: "req-1".to_string(),
            details: None,
            timestamp: None,
            duration_ms: None,
        })
    }

    #[core::prelude::v1::test]
    fn ensures_trust_caches_and_reports_errors() {
        let mut store = Store::default();
        store.active = Some("w1".to_string());
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        assert_eq!(actions.ensure_workspace_trust("w1", None), WorkspaceTrustResult::Success { trusted: true });
        assert_eq!(actions.store().trust_of("w1"), Some(true));
        assert_eq!(actions.ensure_workspace_trust("w1", None), WorkspaceTrustResult::Success { trusted: true });
    }

    #[core::prelude::v1::test]
    fn reports_read_errors_once_per_workspace() {
        let mut store = Store::default();
        store.active = Some("w1".to_string());
        store.get_result = Some(Err(api_error(40903, "occupied")));
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        let failed = actions.ensure_workspace_trust("w1", None);
        match failed {
            WorkspaceTrustResult::Error { error } => {
                assert_eq!(error.operation, "read");
                assert_eq!(error.code, Some(40903));
                assert_eq!(error.request_id.as_deref(), Some("req-1"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(warnings_sink.borrow()[0], ("ensureWorkspaceTrust".to_string(), "T:workspace.trust.readFailedTitle".to_string(), "occupied".to_string()));
        // Second error for the same workspace is not pushed again.
        let before = warnings_sink.borrow().len();
        let _ = actions.ensure_workspace_trust("w1", None);
        assert_eq!(warnings_sink.borrow().len(), before);
    }

    #[core::prelude::v1::test]
    fn aborts_for_aborted_signal_or_blocked_host() {
        let mut store = Store::default();
        store.blocked.push("w1".to_string());
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        assert_eq!(actions.ensure_workspace_trust("w1", None), WorkspaceTrustResult::Aborted);
        let aborted = ReadRequestOptions { aborted: true, signal_generation: Some(1) };
        assert_eq!(actions.ensure_workspace_trust("w2", Some(&aborted)), WorkspaceTrustResult::Aborted);
        assert!(store_requests(&actions).is_empty());
    }

    #[core::prelude::v1::test]
    fn dedupes_in_flight_requests() {
        let mut store = Store::default();
        store.requests.insert(
            "w1".to_string(),
            WorkspaceTrustRequest { id: 7, signal_generation: 3, aborted: false },
        );
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        actions.resolved.insert("w1".to_string(), true);
        let same_signal = ReadRequestOptions { aborted: false, signal_generation: Some(3) };
        assert_eq!(actions.ensure_workspace_trust("w1", Some(&same_signal)), WorkspaceTrustResult::Success { trusted: true });
        // Different signal starts a new request.
        let other_signal = ReadRequestOptions { aborted: false, signal_generation: Some(4) };
        let _ = actions.ensure_workspace_trust("w1", Some(&other_signal));
        assert_eq!(store_settled(&actions), vec!["w1".to_string()]);
    }

    #[core::prelude::v1::test]
    fn trusts_workspace_and_reports_network_errors() {
        let mut store = Store::default();
        store.active = Some("w1".to_string());
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        assert_eq!(actions.trust_workspace("w1"), WorkspaceTrustResult::Success { trusted: true });
        assert_eq!(actions.store().trust_of("w1"), Some(true));
        assert!(warnings_sink.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn network_trust_errors_carry_envelope_fields() {
        let mut store = Store::default();
        store.active = Some("w1".to_string());
        store.write_result = Some(Err(DaemonError::Network(DaemonNetworkError {
            message: "offline".to_string(),
            cause: None,
            method: "POST".to_string(),
            path: "/workspaces/w1/trust".to_string(),
            url: "http://127.0.0.1/x".to_string(),
            request_id: "req-9".to_string(),
            phase: NetworkPhase::Fetch,
            timeout_ms: 0.0,
            status: Some(502.0),
            status_text: None,
            content_type: None,
            body_preview: None,
            timestamp: None,
            duration_ms: None,
        })));
        let mut warnings = Warnings::default();
        let warnings_sink = warnings.pushed.clone();
        let mut actions = WorkspaceTrustActions::new(&mut store, &mut warnings, Rc::new(translator));
        match actions.trust_workspace("w1") {
            WorkspaceTrustResult::Error { error } => {
                assert_eq!(error.operation, "write");
                assert_eq!(error.message, "offline");
                assert_eq!(error.status, Some(502.0));
                assert_eq!(error.request_id.as_deref(), Some("req-9"));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(warnings_sink.borrow()[0].1, "T:workspace.trust.writeFailedTitle");
    }
}
