use crate::packages::app_core::src::api::daemon::http::Http;
use crate::packages::app_core::src::api::errors::{DaemonApiError, DaemonError, DaemonNetworkError, NetworkErrorCause, NetworkPhase};
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock, Weak};

struct Connection {
    http: Http,
}

fn active_connection() -> &'static Mutex<Weak<Connection>> {
    static CONNECTION: OnceLock<Mutex<Weak<Connection>>> = OnceLock::new();
    CONNECTION.get_or_init(|| Mutex::new(Weak::new()))
}

pub struct DesktopDaemonConnection(Arc<Connection>);

impl DesktopDaemonConnection {
    pub fn attach(http: &Http) -> Self {
        let connection = Arc::new(Connection { http: http.clone() });
        *active_connection().lock().unwrap_or_else(|error| error.into_inner()) = Arc::downgrade(&connection);
        Self(connection)
    }
}

impl Drop for DesktopDaemonConnection {
    fn drop(&mut self) {
        crate::apps::desktop::src::renderer::lib::feedbackReceipt::clear_native_feedback_accounts(&self.0.http);
        crate::apps::desktop::src::renderer::components::feedback::FeedbackLogin::clear_requests(&self.0.http);
        let mut current = active_connection().lock().unwrap_or_else(|error| error.into_inner());
        if current.ptr_eq(&Arc::downgrade(&self.0)) { *current = Weak::new(); }
    }
}

pub fn desktop_daemon_http() -> Result<Http, DaemonError> {
    active_connection().lock().unwrap_or_else(|error| error.into_inner())
        .upgrade().map(|connection| connection.http.clone())
        .ok_or_else(|| DaemonError::Other { name: Some("Unavailable".to_string()), message: "Desktop daemon connection is not ready".to_string() })
}

pub fn request(method: &str, path: &str, body: Option<Value>) -> Result<Value, DaemonError> {
    request_from_http(&desktop_daemon_http()?, method, path, body)
}

pub fn request_from_http(http: &Http, method: &str, path: &str, body: Option<Value>) -> Result<Value, DaemonError> {
    let started = std::time::Instant::now();
    http.request_detailed(method, path, body).map_err(|(code, message, details)| {
        if code == 0 {
            let lower = message.to_ascii_lowercase();
            let cause = if lower.contains("cancelled") { "AbortError" } else if lower.contains("timed out") || lower.contains("timeout") { "TimeoutError" } else { "NetworkError" };
            DaemonError::Network(DaemonNetworkError {
                message, cause: Some(NetworkErrorCause { name: cause.to_string() }),
                method: method.to_string(), path: path.to_string(), url: format!("http://{}{path}", http.addr),
                request_id: String::new(), phase: NetworkPhase::Fetch, timeout_ms: 40000.0,
                status: None, status_text: None, content_type: None, body_preview: None,
                timestamp: None, duration_ms: Some(started.elapsed().as_secs_f64() * 1000.0),
            })
        } else {
            let mut error = DaemonApiError::new(Some(code), message, "");
            error.details = (!details.is_null()).then_some(details);
            DaemonError::Api(error)
        }
    })
}
