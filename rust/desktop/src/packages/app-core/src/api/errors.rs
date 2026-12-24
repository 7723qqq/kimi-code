//! Port of packages/app-core/src/api/errors.ts.

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub struct DaemonApiError {
    pub code: Option<i64>,
    pub message: String,
    pub request_id: String,
    pub details: Option<Value>,
    pub timestamp: Option<f64>,
    pub duration_ms: Option<f64>,
}

impl DaemonApiError {
    pub fn new(code: Option<i64>, message: impl Into<String>, request_id: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            request_id: request_id.into(),
            details: None,
            timestamp: None,
            duration_ms: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkErrorCause {
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkPhase {
    Fetch,
    Parse,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DaemonNetworkError {
    pub message: String,
    pub cause: Option<NetworkErrorCause>,
    pub method: String,
    pub path: String,
    pub url: String,
    pub request_id: String,
    pub phase: NetworkPhase,
    pub timeout_ms: f64,
    pub status: Option<f64>,
    pub status_text: Option<String>,
    pub content_type: Option<String>,
    pub body_preview: Option<String>,
    pub timestamp: Option<f64>,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileTooLargeError {
    pub size: f64,
    pub limit: f64,
}

impl FileTooLargeError {
    pub fn message(&self) -> String {
        format!(
            "file too large to preview: {} bytes (limit {})",
            js_number(self.size),
            js_number(self.limit)
        )
    }
}

fn js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e21 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DaemonError {
    Api(DaemonApiError),
    Network(DaemonNetworkError),
    FileTooLarge(FileTooLargeError),
    Other { name: Option<String>, message: String },
}

impl DaemonError {
    pub fn message(&self) -> String {
        match self {
            Self::Api(error) => error.message.clone(),
            Self::Network(error) => error.message.clone(),
            Self::FileTooLarge(error) => error.message(),
            Self::Other { message, .. } => message.clone(),
        }
    }
}

pub const SESSION_EXPORT_TOO_LARGE_CODE: i64 = 41301;
pub const REQUEST_BODY_TOO_LARGE_CODE: i64 = 41307;
pub const SESSION_BUSY_CODE: i64 = 40901;
pub const SESSION_NOT_FOUND_CODE: i64 = 40401;
pub const PAGE_TOKEN_MISMATCH_CODE: i64 = 40922;
pub const SESSION_STALE_CODE: i64 = 40932;
pub const PROMPT_OPTIMIZER_TIMEOUT_CODE: i64 = 40948;
pub const SESSION_OCCUPIED_CODE: i64 = 40931;
pub const FS_VALIDATION_FAILED_CODE: i64 = 40001;
pub const FS_PATH_NOT_FOUND_CODE: i64 = 40409;
pub const FS_PERMISSION_DENIED_CODE: i64 = 40411;
pub const FS_ALREADY_EXISTS_CODE: i64 = 40919;
pub const FS_GIT_UNAVAILABLE_CODE: i64 = 40908;
pub const FS_DIRECTORY_NOT_FOUND_CODE: i64 = 40427;
pub const WORKTREE_NOT_FOUND_CODE: i64 = 40428;
pub const WORKTREE_STATE_INVALID_CODE: i64 = 40939;
pub const WORKTREE_REMOVE_FAILED_CODE: i64 = 40937;
pub const WORKTREE_UNSUPPORTED_CODE: i64 = 40938;

pub fn is_daemon_api_error(error: &DaemonError) -> bool {
    matches!(error, DaemonError::Api(api) if api.code.is_some())
}

pub fn is_daemon_network_error(error: &DaemonError) -> bool {
    matches!(error, DaemonError::Network(_))
}

pub fn is_daemon_timeout_error(error: &DaemonError) -> bool {
    matches!(
        error,
        DaemonError::Network(network)
            if network
                .cause
                .as_ref()
                .map(|cause| cause.name == "TimeoutError")
                .unwrap_or(false)
    )
}

pub fn is_file_too_large_error(error: &DaemonError) -> bool {
    matches!(error, DaemonError::FileTooLarge(_))
}

fn api_code(error: &DaemonError) -> Option<i64> {
    match error {
        DaemonError::Api(api) => api.code,
        _ => None,
    }
}

pub fn is_page_token_mismatch_error(error: &DaemonError) -> bool {
    is_daemon_api_error(error) && api_code(error) == Some(PAGE_TOKEN_MISMATCH_CODE)
}

pub fn is_prompt_optimizer_timeout_error(error: &DaemonError) -> bool {
    is_daemon_api_error(error) && api_code(error) == Some(PROMPT_OPTIMIZER_TIMEOUT_CODE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorktreeRemoveReason {
    InUse,
    SessionBusy,
    Unknown,
}

pub fn worktree_remove_failure(
    error: &DaemonError,
) -> Option<(WorktreeRemoveReason, String)> {
    let DaemonError::Api(api) = error else {
        return None;
    };
    if api.code != Some(WORKTREE_REMOVE_FAILED_CODE) {
        return None;
    }
    let details = api
        .details
        .as_ref()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let reason = match details.get("reason").and_then(Value::as_str) {
        Some("in_use") => WorktreeRemoveReason::InUse,
        Some("session_busy") => WorktreeRemoveReason::SessionBusy,
        _ => WorktreeRemoveReason::Unknown,
    };
    let output = details
        .get("output")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| api.message.clone());
    Some((reason, output))
}

pub fn is_session_stale_error(error: &DaemonError) -> bool {
    is_daemon_api_error(error) && api_code(error) == Some(SESSION_STALE_CODE)
}

pub fn is_session_occupied_error(error: &DaemonError) -> bool {
    is_daemon_api_error(error) && api_code(error) == Some(SESSION_OCCUPIED_CODE)
}

fn holder_field(error: &DaemonError, field: &str) -> Option<String> {
    let DaemonError::Api(api) = error else {
        return None;
    };
    if api.code != Some(SESSION_OCCUPIED_CODE) {
        return None;
    }
    let value = api.details.as_ref()?.get("holder")?.get(field)?.as_str()?;
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

pub fn session_occupied_holder_client(error: &DaemonError) -> Option<String> {
    holder_field(error, "clientIdentity")
}

pub fn session_occupied_holder_display_name(error: &DaemonError) -> Option<String> {
    holder_field(error, "clientDisplayName")
}

pub fn api_error(code: Option<i64>, message: &str) -> DaemonError {
    DaemonError::Api(DaemonApiError::new(code, message, "request-1"))
}

pub fn api_error_with_details(code: i64, message: &str, details: Value) -> DaemonError {
    let mut error = DaemonApiError::new(Some(code), message, "request-1");
    error.details = Some(details);
    DaemonError::Api(error)
}

pub fn error_details_holder(display_name: &str, client_identity: &str) -> Value {
    json!({
        "holder": {
            "clientDisplayName": display_name,
            "clientIdentity": client_identity
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn network(cause_name: Option<&str>) -> DaemonError {
        DaemonError::Network(DaemonNetworkError {
            message: "net".to_string(),
            cause: cause_name.map(|name| NetworkErrorCause { name: name.to_string() }),
            method: "GET".to_string(),
            path: "/x".to_string(),
            url: "http://localhost/x".to_string(),
            request_id: "r".to_string(),
            phase: NetworkPhase::Fetch,
            timeout_ms: 1000.0,
            status: None,
            status_text: None,
            content_type: None,
            body_preview: None,
            timestamp: None,
            duration_ms: None,
        })
    }

    #[core::prelude::v1::test]
    fn classifies_errors() {
        assert!(is_daemon_timeout_error(&network(Some("TimeoutError"))));
        assert!(!is_daemon_timeout_error(&network(Some("AbortError"))));
        let occupied = api_error_with_details(
            SESSION_OCCUPIED_CODE,
            "busy",
            error_details_holder("Alice", "web-1"),
        );
        assert!(is_session_occupied_error(&occupied));
        assert_eq!(session_occupied_holder_display_name(&occupied).as_deref(), Some("Alice"));
        assert_eq!(session_occupied_holder_client(&occupied).as_deref(), Some("web-1"));
        assert!(is_session_stale_error(&api_error(Some(SESSION_STALE_CODE), "stale")));
        assert!(DaemonApiError::new(None, "m", "r").code.is_none());
        assert_eq!(DaemonError::Other { name: None, message: "x".to_string() }.message(), "x");
    }

    #[core::prelude::v1::test]
    fn reports_worktree_remove_failures() {
        let err = api_error_with_details(
            WORKTREE_REMOVE_FAILED_CODE,
            "failed",
            json!({"reason": "session_busy", "output": "locked"}),
        );
        assert_eq!(
            worktree_remove_failure(&err),
            Some((WorktreeRemoveReason::SessionBusy, "locked".to_string()))
        );
        let fallback = api_error_with_details(WORKTREE_REMOVE_FAILED_CODE, "failed", json!({}));
        assert_eq!(
            worktree_remove_failure(&fallback),
            Some((WorktreeRemoveReason::Unknown, "failed".to_string()))
        );
        assert!(worktree_remove_failure(&api_error(Some(1), "x")).is_none());
    }
}