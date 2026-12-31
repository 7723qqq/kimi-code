//! Port of `apps/desktop/src/backend/browser/host-client.ts` (146 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::backend::browser::host::{
    BrowserDialogReminder, BrowserDialogStopHeader, DesktopBrowserHostState,
};
use crate::apps::desktop::src::backend::diagnostics::track::try_send_desktop_event;
use crate::apps::desktop::src::shared::browser_run::BrowserSubagentRun;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/host-client.ts";
pub const TS_LINES: usize = 146;

pub const TS_FUNCTIONS: &[&str] = &[
    "controlFrom",
    "createDesktopBrowserHostClient",
    "request",
    "refresh",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DesktopBrowserHostClient", "interface"),
    ("DesktopBrowserHostClientOptions", "interface"),
    ("createDesktopBrowserHostClient", "function"),
];

pub const STATE_POLL_MS: u64 = 1000;
pub const CONTROL_REQUEST_TIMEOUT_MS: f64 = 10_000.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostRunResponse {
    pub result: Option<Value>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopBrowserHostClientOptions {
    pub controlTimeoutMs: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostClientError {
    pub message: String,
}

impl HostClientError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for HostClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HostClientError {}

static NEXT_SIGNAL_ID: AtomicUsize = AtomicUsize::new(1);

pub struct BrowserAbortSignal {
    id: usize,
    aborted: AtomicBool,
    listeners: Mutex<Vec<Arc<dyn Fn() + Send + Sync>>>,
}

impl BrowserAbortSignal {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            id: NEXT_SIGNAL_ID.fetch_add(1, Ordering::SeqCst),
            aborted: AtomicBool::new(false),
            listeners: Mutex::new(Vec::new()),
        })
    }

    pub fn id(&self) -> usize {
        self.id
    }

    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }

    pub fn abort(&self) {
        if self.aborted.swap(true, Ordering::SeqCst) {
            return;
        }
        let listeners: Vec<Arc<dyn Fn() + Send + Sync>> =
            std::mem::take(&mut *self.listeners.lock().unwrap());
        for listener in listeners {
            listener();
        }
    }

    pub fn add_abort_listener(&self, listener: Arc<dyn Fn() + Send + Sync>) {
        if self.aborted() {
            listener();
            return;
        }
        self.listeners.lock().unwrap().push(listener);
    }
}

#[derive(Clone)]
pub struct HostHttpInit {
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
    pub timeout_ms: Option<f64>,
    pub signal: Option<Arc<BrowserAbortSignal>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostHttpResponse {
    pub ok: bool,
    pub status: u16,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostHttpError {
    pub name: String,
    pub message: String,
}

impl HostHttpError {
    pub fn new(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            message: message.into(),
        }
    }
}

pub trait BrowserHostHttp: Send + Sync {
    fn fetch(
        &self,
        url: &str,
        init: &HostHttpInit,
    ) -> Result<HostHttpResponse, HostHttpError>;
}

fn http_override_cell() -> &'static Mutex<Option<Arc<dyn BrowserHostHttp>>> {
    static CELL: OnceLock<Mutex<Option<Arc<dyn BrowserHostHttp>>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_browser_host_http(next: Option<Arc<dyn BrowserHostHttp>>) {
    *http_override_cell().lock().unwrap() = next;
}

fn resolve_http() -> Arc<dyn BrowserHostHttp> {
    http_override_cell()
        .lock()
        .unwrap()
        .clone()
        .unwrap_or_else(|| Arc::new(ReqwestBrowserHostHttp))
}

pub struct ReqwestBrowserHostHttp;

fn reqwest_call(url: &str, init: &HostHttpInit) -> Result<HostHttpResponse, HostHttpError> {
    let mut builder = reqwest::blocking::Client::builder();
    if let Some(timeout_ms) = init.timeout_ms {
        let millis = if timeout_ms.is_finite() && timeout_ms > 0.0 {
            timeout_ms as u64
        } else {
            0
        };
        builder = builder.timeout(Duration::from_millis(millis));
    }
    let client = builder
        .build()
        .map_err(|error| HostHttpError::new("Error", error.to_string()))?;
    let method = init
        .method
        .parse::<reqwest::Method>()
        .map_err(|error| HostHttpError::new("Error", error.to_string()))?;
    let mut request = client.request(method, url);
    for (name, value) in &init.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    if let Some(body) = &init.body {
        request = request.body(body.clone());
    }
    let response = request.send().map_err(|error| {
        if error.is_timeout() {
            HostHttpError::new("TimeoutError", error.to_string())
        } else {
            HostHttpError::new("Error", error.to_string())
        }
    })?;
    let status = response.status();
    let ok = status.is_success();
    let text = response.text().unwrap_or_default();
    Ok(HostHttpResponse {
        ok,
        status: status.as_u16(),
        text,
    })
}

impl BrowserHostHttp for ReqwestBrowserHostHttp {
    fn fetch(
        &self,
        url: &str,
        init: &HostHttpInit,
    ) -> Result<HostHttpResponse, HostHttpError> {
        if let Some(signal) = &init.signal {
            if signal.aborted() {
                return Err(HostHttpError::new("AbortError", "This operation was aborted"));
            }
            let url_owned = url.to_string();
            let init_owned = init.clone();
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                let result = reqwest_call(&url_owned, &init_owned);
                let _ = tx.send(result);
            });
            loop {
                if signal.aborted() {
                    return Err(HostHttpError::new("AbortError", "This operation was aborted"));
                }
                match rx.recv_timeout(Duration::from_millis(5)) {
                    Ok(result) => return result,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(HostHttpError::new("Error", "request cancelled"))
                    }
                }
            }
        }
        reqwest_call(url, init)
    }
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() || "-_.!~*'()".contains(ch) {
            out.push(ch);
        } else {
            let mut buffer = [0u8; 4];
            for byte in ch.encode_utf8(&mut buffer).as_bytes() {
                out.push('%');
                out.push_str(&format!("{byte:02X}"));
            }
        }
    }
    out
}

pub type ControlListener = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ControlKey {
    Agent,
    Subagent,
}

pub struct ControlSubscription {
    control: Arc<HostAgentControl>,
    id: usize,
}

impl ControlSubscription {
    pub fn unsubscribe(&self) -> bool {
        let mut listeners = self.control.listeners.lock().unwrap();
        let before = listeners.len();
        listeners.retain(|(id, _)| *id != self.id);
        listeners.len() != before
    }

    pub fn call(&self) -> bool {
        self.unsubscribe()
    }
}

pub struct HostAgentControl {
    state: Arc<Mutex<HostClientState>>,
    key: ControlKey,
    current: Mutex<Option<bool>>,
    listeners: Mutex<Vec<(usize, ControlListener)>>,
    next_listener_id: AtomicUsize,
}

impl HostAgentControl {
    fn new(state: Arc<Mutex<HostClientState>>, key: ControlKey) -> Arc<Self> {
        Arc::new(Self {
            state,
            key,
            current: Mutex::new(None),
            listeners: Mutex::new(Vec::new()),
            next_listener_id: AtomicUsize::new(1),
        })
    }

    pub fn enabled(&self) -> bool {
        let value = {
            let state = self.state.lock().unwrap();
            match self.key {
                ControlKey::Agent => state.state.agent_control,
                ControlKey::Subagent => state.state.subagent_control,
            }
        };
        let mut current = self.current.lock().unwrap();
        if *current != Some(value) {
            *current = Some(value);
        }
        value
    }

    pub fn on_did_change(self: &Arc<Self>, listener: ControlListener) -> ControlSubscription {
        let id = self.next_listener_id.fetch_add(1, Ordering::SeqCst);
        self.listeners.lock().unwrap().push((id, listener));
        ControlSubscription {
            control: self.clone(),
            id,
        }
    }

    pub fn notify(&self, enabled: bool) {
        {
            let mut current = self.current.lock().unwrap();
            if *current == Some(enabled) {
                return;
            }
            *current = Some(enabled);
        }
        let listeners: Vec<ControlListener> = self
            .listeners
            .lock()
            .unwrap()
            .iter()
            .map(|(_, listener)| listener.clone())
            .collect();
        for listener in listeners {
            listener(enabled);
        }
    }
}

struct HostClientState {
    state: DesktopBrowserHostState,
    closed: bool,
    refreshing: bool,
    last_refresh_result: Option<Result<(), HostClientError>>,
}

struct PendingInit {
    method: String,
    body: Option<String>,
    signal: Option<Arc<BrowserAbortSignal>>,
}

struct ClientInner {
    url: String,
    token: String,
    control_timeout_ms: f64,
    state: Arc<Mutex<HostClientState>>,
    refresh_cv: Condvar,
    agent_control: Arc<HostAgentControl>,
    subagent_control: Arc<HostAgentControl>,
    http: Arc<dyn BrowserHostHttp>,
    poll_stop: Mutex<bool>,
    poll_cv: Condvar,
}

fn request_json(
    inner: &ClientInner,
    path: &str,
    init: PendingInit,
    timeout_ms: Option<f64>,
) -> Result<Value, HostClientError> {
    let base = reqwest::Url::parse(&inner.url)
        .map_err(|error| HostClientError::new(error.to_string()))?;
    let target = base
        .join(path)
        .map_err(|error| HostClientError::new(error.to_string()))?;
    let mut headers = vec![(
        "Authorization".to_string(),
        format!("Bearer {}", inner.token),
    )];
    if init.body.is_some() {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    let timeout_for_signal = match &init.signal {
        Some(_) => None,
        None => timeout_ms,
    };
    let http_init = HostHttpInit {
        method: init.method.clone(),
        headers,
        body: init.body.clone(),
        timeout_ms: timeout_for_signal,
        signal: init.signal.clone(),
    };
    let response = match inner.http.fetch(target.as_str(), &http_init) {
        Ok(response) => response,
        Err(error) => {
            if timeout_ms.is_some()
                && init.signal.is_none()
                && error.name == "TimeoutError"
            {
                return Err(HostClientError::new(format!(
                    "Browser host {path} timed out after {}ms",
                    timeout_ms.unwrap() as i64
                )));
            }
            return Err(HostClientError::new(error.message));
        }
    };
    if !response.ok {
        return Err(HostClientError::new(format!(
            "Browser host {path} failed: {} {}",
            response.status, response.text
        )));
    }
    serde_json::from_str::<Value>(&response.text)
        .map_err(|error| HostClientError::new(error.to_string()))
}

impl ClientInner {
    fn request(
        &self,
        path: &str,
        init: PendingInit,
        timeout_ms: Option<f64>,
    ) -> Result<Value, HostClientError> {
        request_json(self, path, init, timeout_ms)
    }

    fn fetch_and_apply_state(&self) -> Result<(), HostClientError> {
        let response = self.request(
            "/state",
            PendingInit {
                method: "GET".to_string(),
                body: None,
                signal: None,
            },
            Some(self.control_timeout_ms),
        )?;
        let next = response
            .as_object()
            .ok_or_else(|| HostClientError::new("Browser host /state returned invalid JSON"))?;
        let next_state = DesktopBrowserHostState {
            agent_control: next.get("agentControl") == Some(&Value::Bool(true)),
            subagent_control: next.get("subagentControl") == Some(&Value::Bool(true)),
            local_files: next.get("localFiles") == Some(&Value::Bool(true)),
        };
        let previous = {
            let mut state = self.state.lock().unwrap();
            let previous = state.state.clone();
            state.state = next_state.clone();
            previous
        };
        if previous.agent_control != next_state.agent_control {
            self.agent_control.notify(next_state.agent_control);
        }
        if previous.subagent_control != next_state.subagent_control {
            self.subagent_control.notify(next_state.subagent_control);
        }
        Ok(())
    }

    fn refresh_internal(
        &self,
        started: Option<mpsc::Sender<()>>,
    ) -> Result<(), HostClientError> {
        {
            let mut state = self.state.lock().unwrap();
            if state.closed {
                if let Some(tx) = started {
                    let _ = tx.send(());
                }
                return Ok(());
            }
            if state.refreshing {
                if let Some(tx) = started {
                    let _ = tx.send(());
                }
                while state.refreshing {
                    state = self.refresh_cv.wait(state).unwrap();
                }
                return state.last_refresh_result.clone().unwrap_or(Ok(()));
            }
            state.refreshing = true;
            if let Some(tx) = started {
                let _ = tx.send(());
            }
        }
        let result = self.fetch_and_apply_state();
        {
            let mut state = self.state.lock().unwrap();
            state.last_refresh_result = Some(result.clone());
            state.refreshing = false;
            self.refresh_cv.notify_all();
        }
        result
    }

    fn close(&self) {
        {
            let mut state = self.state.lock().unwrap();
            if state.closed {
                return;
            }
            state.closed = true;
        }
        let mut stop = self.poll_stop.lock().unwrap();
        *stop = true;
        self.poll_cv.notify_all();
    }
}

#[derive(Clone)]
pub struct DesktopBrowserHostClient {
    pub url: String,
    pub token: String,
    pub agent_control: Arc<HostAgentControl>,
    pub subagent_control: Arc<HostAgentControl>,
    inner: Arc<ClientInner>,
}

pub fn subagent_run_json(run: &BrowserSubagentRun) -> Value {
    json!({
        "agentId": run.agent_id,
        "generation": run.generation,
        "turnId": run.turn_id,
    })
}

fn parse_dialog_reminder(value: &Value) -> BrowserDialogReminder {
    let Some(object) = value.as_object() else {
        return BrowserDialogReminder::default();
    };
    let tabs = object
        .get("tabs")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| BrowserDialogStopHeader {
                    tab_id: item
                        .get("tabId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    title: item
                        .get("title")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    url: item
                        .get("url")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
                .collect()
        })
        .unwrap_or_default();
    BrowserDialogReminder {
        tabs,
        pending_dialogs: object
            .get("pendingDialogs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        handled_dialogs: object
            .get("handledDialogs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        more: object.get("more") == Some(&Value::Bool(true)),
    }
}

impl DesktopBrowserHostClient {
    pub fn local_files_enabled(&self) -> bool {
        self.inner.state.lock().unwrap().state.local_files
    }

    pub fn refresh(&self) -> Result<(), HostClientError> {
        self.inner.refresh_internal(None)
    }

    pub fn close(&self) {
        self.inner.close();
    }

    pub fn state(&self) -> Result<DesktopBrowserHostState, HostClientError> {
        self.refresh()?;
        Ok(self.inner.state.lock().unwrap().state.clone())
    }

    pub fn run(
        &self,
        input: &Value,
        signal: Option<Arc<BrowserAbortSignal>>,
        session_id: Option<&str>,
        run: Option<&BrowserSubagentRun>,
        image_max_edge_px: Option<u32>,
    ) -> Result<Value, HostClientError> {
        let mut body = serde_json::Map::new();
        body.insert("input".to_string(), input.clone());
        if let Some(session_id) = session_id {
            body.insert("sessionId".to_string(), Value::String(session_id.to_string()));
        }
        if let Some(run) = run {
            body.insert("run".to_string(), subagent_run_json(run));
        }
        if let Some(edge) = image_max_edge_px {
            body.insert("imageMaxEdgePx".to_string(), json!(edge));
        }
        let payload = self.inner.request(
            "/run",
            PendingInit {
                method: "POST".to_string(),
                body: Some(Value::Object(body).to_string()),
                signal,
            },
            None,
        )?;
        let Some(object) = payload.as_object() else {
            return Err(HostClientError::new("Browser host returned no result"));
        };
        if let Some(result) = object.get("result") {
            return Ok(result.clone());
        }
        let message = object
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Browser host returned no result")
            .to_string();
        Err(HostClientError::new(message))
    }

    pub fn takeover_refusal(
        &self,
        input: &Value,
        session_id: &str,
        run: Option<&BrowserSubagentRun>,
        signal: Option<Arc<BrowserAbortSignal>>,
    ) -> Result<Option<Value>, HostClientError> {
        let mut body = serde_json::Map::new();
        body.insert("input".to_string(), input.clone());
        body.insert("sessionId".to_string(), Value::String(session_id.to_string()));
        if let Some(run) = run {
            body.insert("run".to_string(), subagent_run_json(run));
        }
        let payload = self.inner.request(
            "/takeover-refusal",
            PendingInit {
                method: "POST".to_string(),
                body: Some(Value::Object(body).to_string()),
                signal,
            },
            Some(self.inner.control_timeout_ms),
        )?;
        match payload.get("result") {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Ok(Some(value.clone())),
        }
    }

    pub fn collect_dialogs(
        &self,
        session_id: &str,
    ) -> Result<Option<BrowserDialogReminder>, HostClientError> {
        let path = format!("/dialogs?sessionId={}", encode_uri_component(session_id));
        let payload = self.inner.request(
            &path,
            PendingInit {
                method: "GET".to_string(),
                body: None,
                signal: None,
            },
            Some(self.inner.control_timeout_ms),
        )?;
        let reminder = payload.get("reminder");
        match reminder {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Ok(Some(parse_dialog_reminder(value))),
        }
    }

    pub fn forget_session(&self, session_id: &str) {
        let _ = self.inner.request(
            "/dialogs/forget",
            PendingInit {
                method: "POST".to_string(),
                body: Some(json!({ "sessionId": session_id }).to_string()),
                signal: None,
            },
            Some(self.inner.control_timeout_ms),
        );
    }

    pub fn restore_subagent_runs(&self) {
        let _ = self.inner.request(
            "/restore-subagent-runs",
            PendingInit {
                method: "POST".to_string(),
                body: None,
                signal: None,
            },
            Some(self.inner.control_timeout_ms),
        );
    }

    pub fn revoke_subagent_run(&self, session_id: &str, run: &BrowserSubagentRun) {
        let _ = self.inner.request(
            "/revoke-subagent-run",
            PendingInit {
                method: "POST".to_string(),
                body: Some(
                    json!({
                        "sessionId": session_id,
                        "run": subagent_run_json(run),
                    })
                    .to_string(),
                ),
                signal: None,
            },
            Some(self.inner.control_timeout_ms),
        );
    }

    pub fn track(&self, event: &str, properties: Option<&Value>) {
        try_send_desktop_event(event, properties);
    }
}

pub fn create_desktop_browser_host_client(
    url: &str,
    token: &str,
    options: DesktopBrowserHostClientOptions,
) -> DesktopBrowserHostClient {
    let control_timeout_ms = options
        .controlTimeoutMs
        .unwrap_or(CONTROL_REQUEST_TIMEOUT_MS);
    let state = Arc::new(Mutex::new(HostClientState {
        state: DesktopBrowserHostState::default(),
        closed: false,
        refreshing: false,
        last_refresh_result: None,
    }));
    let agent_control = HostAgentControl::new(state.clone(), ControlKey::Agent);
    let subagent_control = HostAgentControl::new(state.clone(), ControlKey::Subagent);
    let inner = Arc::new(ClientInner {
        url: url.to_string(),
        token: token.to_string(),
        control_timeout_ms,
        state,
        refresh_cv: Condvar::new(),
        agent_control: agent_control.clone(),
        subagent_control: subagent_control.clone(),
        http: resolve_http(),
        poll_stop: Mutex::new(false),
        poll_cv: Condvar::new(),
    });

    let (started_tx, started_rx) = mpsc::channel();
    let poll_inner = inner.clone();
    thread::spawn(move || {
        let _ = poll_inner.refresh_internal(Some(started_tx));
        loop {
            let stop = poll_inner.poll_stop.lock().unwrap();
            if *stop {
                break;
            }
            let (guard, _) = poll_inner
                .poll_cv
                .wait_timeout(stop, Duration::from_millis(STATE_POLL_MS))
                .unwrap();
            if *guard {
                break;
            }
            drop(guard);
            let _ = poll_inner.refresh_internal(None);
        }
    });
    let _ = started_rx.recv();

    DesktopBrowserHostClient {
        url: url.to_string(),
        token: token.to_string(),
        agent_control,
        subagent_control,
        inner,
    }
}

/// `controlFrom(state, key)`: builds a reactive control handle backed by the
/// shared client state and key.
fn control_from(state: Arc<Mutex<HostClientState>>, key: ControlKey) -> Arc<HostAgentControl> {
    HostAgentControl::new(state, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    struct ScriptedHttp {
        calls: Mutex<Vec<(String, HostHttpInit)>>,
        on_call: Box<dyn Fn(&str, &HostHttpInit) -> Result<HostHttpResponse, HostHttpError> + Send + Sync>,
    }

    impl BrowserHostHttp for ScriptedHttp {
        fn fetch(
            &self,
            url: &str,
            init: &HostHttpInit,
        ) -> Result<HostHttpResponse, HostHttpError> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), init.clone()));
            (self.on_call)(url, init)
        }
    }

    struct HangingHttp {
        calls: Mutex<Vec<(String, HostHttpInit)>>,
    }

    impl HangingHttp {
        fn new() -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
            }
        }

        fn count(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    impl BrowserHostHttp for HangingHttp {
        fn fetch(
            &self,
            url: &str,
            init: &HostHttpInit,
        ) -> Result<HostHttpResponse, HostHttpError> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_string(), init.clone()));
            if let Some(timeout) = init.timeout_ms {
                thread::sleep(Duration::from_millis(timeout as u64));
                return Err(HostHttpError::new("TimeoutError", "The operation timed out"));
            }
            if let Some(signal) = &init.signal {
                let (tx, rx) = mpsc::channel();
                let tx = Mutex::new(tx);
                signal.add_abort_listener(Arc::new(move || {
                    let _ = tx.lock().unwrap().send(());
                }));
                let _ = rx.recv_timeout(Duration::from_secs(2));
                return Err(HostHttpError::new("AbortError", "This operation was aborted"));
            }
            Err(HostHttpError::new("Error", "unexpected"))
        }
    }

    fn ok_json(value: Value) -> Result<HostHttpResponse, HostHttpError> {
        Ok(HostHttpResponse {
            ok: true,
            status: 200,
            text: value.to_string(),
        })
    }

    #[core::prelude::v1::test]
    fn times_out_and_uses_a_fresh_request_after_timeout() {
        let _guard = test_lock();
        let http = Arc::new(HangingHttp::new());
        set_browser_host_http(Some(http.clone()));
        let client = create_desktop_browser_host_client(
            "http://127.0.0.1:1/",
            "token",
            DesktopBrowserHostClientOptions {
                controlTimeoutMs: Some(20.0),
            },
        );
        let first = client.refresh().unwrap_err();
        assert_eq!(first.message, "Browser host /state timed out after 20ms");
        let calls_after_first = http.count();
        let second = client.refresh().unwrap_err();
        assert!(second.message.contains("timed out"));
        assert_eq!(http.count(), calls_after_first + 1);
        client.close();
        set_browser_host_http(None);
    }

    #[core::prelude::v1::test]
    fn leaves_run_request_bounded_only_by_caller_signal() {
        let _guard = test_lock();
        let http = Arc::new(HangingHttp::new());
        set_browser_host_http(Some(http.clone()));
        let client = create_desktop_browser_host_client(
            "http://127.0.0.1:1/",
            "token",
            DesktopBrowserHostClientOptions {
                controlTimeoutMs: Some(20.0),
            },
        );
        let signal = BrowserAbortSignal::new();
        let signal_clone = signal.clone();
        let runner = client.clone();
        let pending = thread::spawn(move || {
            runner.run(
                &json!({"operation": "browser.get_history", "protocol": "kimi.browser/1.0.0"}),
                Some(signal_clone),
                Some("session-1"),
                None,
                None,
            )
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut run_call: Option<HostHttpInit> = None;
        while Instant::now() < deadline {
            let calls = http.calls.lock().unwrap();
            if let Some(init) = calls
                .iter()
                .rev()
                .find(|(url, _)| url.ends_with("/run"))
                .map(|(_, init)| init.clone())
            {
                run_call = Some(init);
                break;
            }
            drop(calls);
            thread::sleep(Duration::from_millis(2));
        }
        let init = run_call.expect("run request");
        assert!(init.timeout_ms.is_none());
        assert_eq!(init.signal.as_ref().unwrap().id(), signal.id());
        signal.abort();
        let result = pending.join().unwrap();
        assert!(result.is_err());
        client.close();
        set_browser_host_http(None);
    }

    #[core::prelude::v1::test]
    fn refreshes_state_notifies_controls_and_sends_expected_requests() {
        let _guard = test_lock();
        let state_calls = Arc::new(AtomicUsize::new(0));
        let state_calls_http = state_calls.clone();
        let calls = Arc::new(Mutex::new(Vec::<String>::new()));
        let calls_http = calls.clone();
        let http = Arc::new(ScriptedHttp {
            calls: Mutex::new(Vec::new()),
            on_call: Box::new(move |url, init| {
                calls_http
                    .lock()
                    .unwrap()
                    .push(format!("{} {}", init.method, url));
                if url.ends_with("/state") {
                    let index = state_calls_http.fetch_add(1, Ordering::SeqCst);
                    return ok_json(if index == 0 {
                        json!({"agentControl": false, "localFiles": false})
                    } else {
                        json!({"agentControl": true, "localFiles": true})
                    });
                }
                if url.contains("/dialogs?sessionId=") {
                    return ok_json(json!({"reminder": {"tabs": [{"tabId": "t1", "title": "T", "url": "https://x"}], "pendingDialogs": [], "handledDialogs": [], "more": true}}));
                }
                if url.ends_with("/run") {
                    return ok_json(json!({"result": {"ok": true}}));
                }
                Err(HostHttpError::new("TimeoutError", "timeout"))
            }),
        });
        set_browser_host_http(Some(http.clone()));
        let client = create_desktop_browser_host_client(
            "http://127.0.0.1:9/base/",
            "secret",
            DesktopBrowserHostClientOptions::default(),
        );
        client.refresh().unwrap();
        assert!(!client.agent_control.enabled());
        assert!(!client.local_files_enabled());
        let seen = Arc::new(Mutex::new(Vec::<bool>::new()));
        let s = seen.clone();
        let subscription = client
            .agent_control
            .on_did_change(Arc::new(move |enabled| s.lock().unwrap().push(enabled)));
        client.refresh().unwrap();
        assert!(client.agent_control.enabled());
        assert!(client.local_files_enabled());
        assert_eq!(seen.lock().unwrap().as_slice(), [true]);
        assert!(subscription.unsubscribe());
        assert!(!subscription.call());
        let requests = http.calls.lock().unwrap();
        let state_call = requests
            .iter()
            .find(|(url, _)| url.ends_with("/state"))
            .unwrap();
        assert_eq!(state_call.0, "http://127.0.0.1:9/state");
        assert_eq!(state_call.1.timeout_ms, Some(10000.0));
        assert!(state_call
            .1
            .headers
            .contains(&("Authorization".to_string(), "Bearer secret".to_string())));
        drop(requests);

        let run = client
            .run(
                &json!({"operation": "browser.get_history"}),
                None,
                Some("s1"),
                None,
                Some(640),
            )
            .unwrap();
        assert_eq!(run, json!({"ok": true}));
        let requests = http.calls.lock().unwrap();
        let run_call = requests
            .iter()
            .rev()
            .find(|(url, _)| url.ends_with("/run"))
            .unwrap();
        let body: Value = serde_json::from_str(run_call.1.body.as_deref().unwrap()).unwrap();
        assert_eq!(body["sessionId"], "s1");
        assert_eq!(body["imageMaxEdgePx"], 640);
        assert!(body.get("run").is_none());
        assert!(run_call.1.timeout_ms.is_none());
        assert!(run_call
            .1
            .headers
            .contains(&("Content-Type".to_string(), "application/json".to_string())));
        drop(requests);

        let reminder = client.collect_dialogs("a b").unwrap().unwrap();
        assert_eq!(reminder.tabs[0].tab_id, "t1");
        assert!(reminder.more);
        let requests = http.calls.lock().unwrap();
        assert!(requests
            .iter()
            .any(|(url, _)| url.ends_with("/dialogs?sessionId=a%20b")));
        drop(requests);
        client.forget_session("s1");
        client.restore_subagent_runs();
        client.revoke_subagent_run(
            "s2",
            &BrowserSubagentRun {
                agent_id: "agent".into(),
                generation: 2,
                turn_id: 3,
            },
        );
        let requests = http.calls.lock().unwrap();
        assert!(requests.iter().any(|(url, init)| url.ends_with("/dialogs/forget")
            && init.body.as_deref() == Some("{\"sessionId\":\"s1\"}")));
        assert!(requests
            .iter()
            .any(|(url, init)| url.ends_with("/restore-subagent-runs") && init.body.is_none()));
        let revoke = requests
            .iter()
            .find(|(url, _)| url.ends_with("/revoke-subagent-run"))
            .unwrap();
        let revoke_body: Value = serde_json::from_str(revoke.1.body.as_deref().unwrap()).unwrap();
        assert_eq!(revoke_body["run"]["agentId"], "agent");
        drop(requests);
        client.close();
        set_browser_host_http(None);

        let error_http = Arc::new(ScriptedHttp {
            calls: Mutex::new(Vec::new()),
            on_call: Box::new(|url, _| {
                if url.ends_with("/state") {
                    return ok_json(json!({"agentControl": false, "subagentControl": true, "localFiles": false}));
                }
                if url.ends_with("/run") {
                    return ok_json(json!({"error": "boom"}));
                }
                Err(HostHttpError::new("Error", "fail"))
            }),
        });
        set_browser_host_http(Some(error_http.clone()));
        let client = create_desktop_browser_host_client(
            "http://127.0.0.1:9",
            "t",
            DesktopBrowserHostClientOptions {
                controlTimeoutMs: Some(50.0),
            },
        );
        client.refresh().unwrap();
        assert!(client.subagent_control.enabled());
        let err = client
            .run(&json!({}), None, None, None, None)
            .unwrap_err();
        assert_eq!(err.message, "boom");
        client.close();
        set_browser_host_http(None);
    }
}