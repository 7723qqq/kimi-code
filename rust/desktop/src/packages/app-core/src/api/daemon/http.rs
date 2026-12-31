//! HTTP transport of the KAP daemon API (daemon/http.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::hostRouting;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub const MAX_HTTP_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DECHUNKED_BYTES: usize = 64 * 1024 * 1024;

#[path = "http-binary.rs"]
mod binary;
pub use binary::{HttpBinaryOptions, HttpBinaryResponse};




pub fn client_header_block() -> String {
    format!(
        "X-Request-Id: {}\r\nX-Kimi-Client-Id: {}\r\nX-Kimi-Client-Name: kimi-code-desktop\r\nX-Kimi-Client-Version: {}\r\nX-Kimi-Client-Ui-Mode: desktop\r\n",
        new_request_id(),
        kimi_client_id(),
        crate::app::identity::native_desktop_version()
    )
}



pub fn read_http_capped(stream: &TcpStream, limit: usize) -> Result<Vec<u8>, String> {
    let mut limited = stream
        .try_clone()
        .map_err(|e| format!("read: {e}"))?
        .take(limit as u64 + 1);
    let mut raw = Vec::new();
    limited
        .read_to_end(&mut raw)
        .map_err(|e| format!("read: {e}"))?;
    if raw.len() > limit {
        return Err(tr_fmt_named(initial_locale(), "HTTP 响应过大（上限 {limit} 字节）", &[("limit", (limit).to_string())]));
    }
    Ok(raw)
}



pub fn dechunk_bytes(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out: Vec<u8> = Vec::new();
    let mut rest: &[u8] = input;
    loop {
        let Some(nl) = rest.windows(2).position(|w| w == b"\r\n") else {
            return Err("dechunk: missing chunk-size line".to_string());
        };
        let size_line = String::from_utf8_lossy(&rest[..nl]).into_owned();
        let size_str = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_str, 16)
            .map_err(|_| format!("dechunk: bad chunk size {size_line:?}"))?;
        if size == 0 {
            return Ok(out);
        }
        let start = nl + 2;
        let end = start
            .checked_add(size)
            .ok_or_else(|| "dechunk: chunk size overflow".to_string())?;
        if end + 2 > rest.len() {
            return Err("dechunk: truncated chunk".to_string());
        }
        if &rest[end..end + 2] != b"\r\n" {
            return Err("dechunk: chunk not CRLF-terminated".to_string());
        }
        out.extend_from_slice(&rest[start..end]);
        if out.len() > MAX_DECHUNKED_BYTES {
            return Err("dechunk: body too large".to_string());
        }
        rest = &rest[end + 2..];
    }
}


pub fn parse_envelope(text: &str) -> Result<Value, String> {
    parse_envelope_allow(text, &[])
}

pub fn parse_envelope_allow(text: &str, allow_codes: &[i64]) -> Result<Value, String> {
    let (head, rest) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| " malformed HTTP response".to_string())?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        dechunk(rest)?
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}: {}", truncate(&body_text, 300)));
    }
    let value: Value = serde_json::from_str(&body_text).map_err(|e| format!("json: {e}"))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 && !allow_codes.contains(&code) {
        return Err(format!(
            "api code {code}: {}",
            value.get("msg").and_then(Value::as_str).unwrap_or("")
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

pub fn parse_envelope_detailed(text: &str) -> Result<Value, (i64, String, Value)> {
    let (head, rest) = text.split_once("\r\n\r\n").ok_or_else(|| {
        (0i64, "malformed HTTP response".to_string(), Value::Null)
    })?;
    let status: u32 = head
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
        match dechunk(rest) {
            Ok(text) => text,
            Err(e) => return Err((status as i64, e, Value::Null)),
        }
    } else {
        rest.to_string()
    };
    if status == 204 && body_text.is_empty() {
        return Ok(Value::Null);
    }
    if !(200..300).contains(&status) {
        return Err((
            status as i64,
            format!("HTTP {status}: {}", truncate(&body_text, 300)),
            Value::Null,
        ));
    }
    let value: Value =
        serde_json::from_str(&body_text).map_err(|e| (0i64, format!("json: {e}"), Value::Null))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        return Err((
            code,
            value
                .get("msg")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            value.get("details").cloned().unwrap_or(Value::Null),
        ));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}





pub fn dechunk(input: &str) -> Result<String, String> {
    let bytes = dechunk_bytes(input.as_bytes())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}



#[derive(Clone, Default)]
pub struct HttpCancellation {
    state: Arc<std::sync::Mutex<HttpCancellationState>>,
}

#[derive(Default)]
struct HttpCancellationState {
    cancelled: bool,
    streams: std::collections::HashMap<u64, TcpStream>,
    next_registration: u64,
}

impl HttpCancellation {
    fn lock(&self) -> std::sync::MutexGuard<'_, HttpCancellationState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn cancel(&self) {
        let mut state = self.lock();
        state.cancelled = true;
        for (_, stream) in state.streams.drain() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.lock().cancelled
    }

    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            Err("HTTP request cancelled".to_string())
        } else {
            Ok(())
        }
    }

    fn register(&self, stream: &TcpStream) -> Result<HttpCancellationRegistration, String> {
        let mut state = self.lock();
        if state.cancelled {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return Err("HTTP request cancelled".to_string());
        }
        let clone = stream.try_clone().map_err(|e| format!("cancel registration: {e}"))?;
        state.next_registration = state.next_registration.wrapping_add(1);
        let registration = state.next_registration;
        state.streams.insert(registration, clone);
        Ok(HttpCancellationRegistration(self.clone(), registration))
    }

    fn connect(&self, addr: &str, timeout: Duration) -> Result<TcpStream, String> {
        use std::net::ToSocketAddrs;
        self.check()?;
        let addresses: Vec<_> = addr
            .to_socket_addrs()
            .map_err(|e| format!("connect {addr}: {e}"))?
            .collect();
        self.check()?;
        if addresses.is_empty() {
            return Err(format!("connect {addr}: no addresses"));
        }
        let started = std::time::Instant::now();
        loop {
            let mut pending = false;
            let mut last_error = None;
            for address in &addresses {
                self.check()?;
                let remaining = timeout.saturating_sub(started.elapsed());
                if remaining.is_zero() {
                    return Err(format!("connect {addr}: timed out"));
                }
                match TcpStream::connect_timeout(address, remaining.min(Duration::from_millis(100))) {
                    Ok(stream) => return Ok(stream),
                    Err(e) => {
                        pending |= matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock);
                        last_error = Some(e);
                    }
                }
            }
            if !pending {
                return Err(format!("connect {addr}: {}", last_error.map(|e| e.to_string()).unwrap_or_default()));
            }
        }
    }
}

struct HttpCancellationRegistration(HttpCancellation, u64);

impl Drop for HttpCancellationRegistration {
    fn drop(&mut self) {
        self.0.lock().streams.remove(&self.1);
    }
}

type HttpLifecycleEntry = (std::sync::Weak<std::sync::Mutex<String>>, HttpCancellation);

fn http_lifecycles() -> &'static std::sync::Mutex<Vec<HttpLifecycleEntry>> {
    static LIFECYCLES: std::sync::OnceLock<std::sync::Mutex<Vec<HttpLifecycleEntry>>> = std::sync::OnceLock::new();
    LIFECYCLES.get_or_init(Default::default)
}

#[derive(Clone)]
pub struct Http {
    pub addr: String,
    pub token: Arc<std::sync::Mutex<String>>,
    pub token_from_file: bool,
    pub host_router: hostRouting::HostRouter,
    pub session_hosts: Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
    pub ws_hosts: Arc<std::sync::Mutex<std::collections::HashMap<String, String>>>,
}

impl Http {
    pub fn attach_lifecycle(&self, cancellation: HttpCancellation) {
        let token = Arc::downgrade(&self.token);
        let mut entries = http_lifecycles().lock().unwrap_or_else(|error| error.into_inner());
        entries.retain(|(owner, _)| owner.strong_count() > 0 && !owner.ptr_eq(&token));
        entries.push((token, cancellation));
    }

    fn lifecycle(&self) -> Option<HttpCancellation> {
        let token = Arc::downgrade(&self.token);
        let mut entries = http_lifecycles().lock().unwrap_or_else(|error| error.into_inner());
        entries.retain(|(owner, _)| owner.strong_count() > 0);
        entries.iter().find(|(owner, _)| owner.ptr_eq(&token)).map(|(_, cancellation)| cancellation.clone())
    }

    fn connect_lifecycle(&self, timeout_secs: u64) -> Result<(TcpStream, Option<HttpCancellationRegistration>), String> {
        match self.lifecycle() {
            Some(cancellation) => {
                let stream = cancellation.connect(&self.addr, Duration::from_secs(timeout_secs))?;
                let registration = cancellation.register(&stream)?;
                Ok((stream, Some(registration)))
            }
            None => Ok((TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?, None)),
        }
    }

    pub fn token(&self) -> String {
        match self.token.lock() {
            Ok(guard) => guard.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn refresh_token(&self) -> bool {
        if !self.token_from_file {
            return false;
        }
        let token_path = kimi_home().join("server.token");
        let Ok(text) = std::fs::read_to_string(&token_path) else {
            return false;
        };
        let fresh = text.trim().to_string();
        if fresh.is_empty() {
            return false;
        }
        let mut guard = match self.token.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if *guard == fresh {
            false
        } else {
            *guard = fresh;
            true
        }
    }

    pub fn apply_ws_hosts(&self, records: &[(String, String)]) {
        // HostRouter.applyHostRecords (hostRouting.ts:312-339): records not in
        // the new list drop their sessions' host mappings; streamSyncs then
        // close/open per-host WS connections (the ws_thread ready gate plus
        // the owner-change break in the read loop are the Rust equivalents).
        self.host_router.applyHostRecords(records);
    }

    pub fn refresh_ws_hosts(&self) {
        // HostRouter.refreshHosts (hostRouting.ts:308-310), best effort: on
        // failure the previous registry stays (TS resets its ready promise).
        let Ok(data) = self.request("GET", "/api/v1/hosts", None) else {
            return;
        };
        let list = data
            .as_array()
            .cloned()
            .or_else(|| data.get("hosts").and_then(Value::as_array).cloned())
            .or_else(|| data.get("items").and_then(Value::as_array).cloned())
            .unwrap_or_default();
        let records: Vec<(String, String)> = list
            .iter()
            .filter_map(|entry| {
                let id = entry.get("id").and_then(Value::as_str)?;
                if id.is_empty() {
                    return None;
                }
                let status = entry
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                Some((id.to_string(), status))
            })
            .collect();
        self.apply_ws_hosts(&records);
    }

    pub fn ws_host_status(&self, host_id: &str) -> Option<String> {
        self.host_router.hostStatus(host_id)
    }

    pub fn ws_hosts_known(&self) -> bool {
        self.host_router.hostsKnown()
    }

    pub fn routed_path(&self, path: &str) -> String {
        self.host_router.routePath(path)
    }
}

impl Http {
    pub fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        self.request_timeout(method, path, body, 40)
    }

    pub fn request_timeout(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        timeout_secs: u64,
    ) -> Result<Value, String> {
        self.request_timeout_allow(method, path, body, timeout_secs, &[])
    }

    pub fn request_allow(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        allow_code: i64,
    ) -> Result<Value, String> {
        self.request_timeout_allow(method, path, body, 40, &[allow_code])
    }

    pub fn request_timeout_allow(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        timeout_secs: u64,
        allow_codes: &[i64],
    ) -> Result<Value, String> {
        self.request_timeout_with_cancellation(method, path, body, timeout_secs, allow_codes, None, || self.refresh_token())
    }

    pub fn request_timeout_cancellable(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        timeout_secs: u64,
        cancellation: &HttpCancellation,
    ) -> Result<Value, String> {
        self.request_timeout_with_cancellation(method, path, body, timeout_secs, &[], Some(cancellation), || self.refresh_token())
    }

    fn request_timeout_with_cancellation(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        timeout_secs: u64,
        allow_codes: &[i64],
        cancellation: Option<&HttpCancellation>,
        refresh_token: impl FnOnce() -> bool,
    ) -> Result<Value, String> {
        let first = self.request_timeout_inner_cancellable(method, path, &body, timeout_secs, allow_codes, cancellation);
        if let Some(cancellation) = cancellation {
            cancellation.check()?;
        }
        let unauthorized = first.as_ref().err().is_some_and(|error| {
            error.starts_with("HTTP 401") || error.starts_with("api code 40101")
        });
        let result = if unauthorized && refresh_token() {
            self.request_timeout_inner_cancellable(method, path, &body, timeout_secs, allow_codes, cancellation)
        } else {
            first
        };
        if let Some(cancellation) = cancellation {
            cancellation.check()?;
        }
        result
    }

    pub fn request_timeout_inner(
        &self,
        method: &str,
        path: &str,
        body: &Option<Value>,
        timeout_secs: u64,
        allow_codes: &[i64],
    ) -> Result<Value, String> {
        self.request_timeout_inner_cancellable(method, path, body, timeout_secs, allow_codes, None)
    }

    fn request_timeout_inner_cancellable(
        &self,
        method: &str,
        path: &str,
        body: &Option<Value>,
        timeout_secs: u64,
        allow_codes: &[i64],
        cancellation: Option<&HttpCancellation>,
    ) -> Result<Value, String> {
        self.request_inner_timed(method, path, body, Some(Duration::from_secs(timeout_secs)), allow_codes, cancellation)
    }

    pub fn request_unbounded(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        self.refresh_token();
        self.request_inner_timed(method, path, &body, None, &[], None)
    }

    pub fn request_unbounded_cancellable(&self, method: &str, path: &str, body: Option<Value>, cancellation: &HttpCancellation) -> Result<Value, String> {
        self.refresh_token();
        self.request_inner_timed(method, path, &body, None, &[], Some(cancellation))
    }

    fn request_inner_timed(
        &self,
        method: &str,
        path: &str,
        body: &Option<Value>,
        timeout: Option<Duration>,
        allow_codes: &[i64],
        cancellation: Option<&HttpCancellation>,
    ) -> Result<Value, String> {
        if let Some(lifecycle) = self.lifecycle() { lifecycle.check()?; }
        let connect_timeout = timeout.unwrap_or(Duration::from_secs(40));
        let (mut stream, _lifecycle_registration) = match cancellation {
            Some(cancellation) => {
                let stream = cancellation.connect(&self.addr, connect_timeout)?;
                let registration = self.lifecycle().map(|lifecycle| lifecycle.register(&stream)).transpose()?;
                (stream, registration)
            }
            None => self.connect_lifecycle(connect_timeout.as_secs())?,
        };
        let _registration = cancellation.map(|cancellation| cancellation.register(&stream)).transpose()?;
        stream.set_read_timeout(timeout).map_err(|e| e.to_string())?;
        stream.set_write_timeout(timeout).map_err(|e| e.to_string())?;
        let payload = body.as_ref().map(|v| v.to_string()).unwrap_or_default();
        let routed_path = self.routed_path(path);
        let mut req = format!(
            "{method} {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: application/json\r\n{}",
            self.addr,
            self.token(),
            client_header_block()
        );
        if body.is_some() {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            ));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(payload.as_bytes()))
            .map_err(|e| format!("write: {e}"))?;
        let raw = read_http_capped(&stream, MAX_HTTP_RESPONSE_BYTES)?;
        parse_envelope_allow(&String::from_utf8_lossy(&raw), allow_codes)
    }

    pub fn request_detailed(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, (i64, String, Value)> {
        self.request_detailed_inner(method, path, body, None)
    }

    pub fn request_detailed_cancellable(&self, method: &str, path: &str, body: Option<Value>, cancellation: &HttpCancellation) -> Result<Value, (i64, String, Value)> {
        self.request_detailed_inner(method, path, body, Some(cancellation))
    }

    fn request_detailed_inner(&self, method: &str, path: &str, body: Option<Value>, cancellation: Option<&HttpCancellation>) -> Result<Value, (i64, String, Value)> {
        self.refresh_token();
        let (mut stream, _lifecycle_registration) = if let Some(cancellation) = cancellation {
            let stream = cancellation.connect(&self.addr, Duration::from_secs(40)).map_err(|error| (0, error, Value::Null))?;
            let registration = self.lifecycle().map(|lifecycle| lifecycle.register(&stream)).transpose().map_err(|error| (0, error, Value::Null))?;
            (stream, registration)
        } else {
            self.connect_lifecycle(40).map_err(|error| (0i64, error, Value::Null))?
        };
        let _registration = cancellation.map(|cancellation| cancellation.register(&stream)).transpose().map_err(|error| (0, error, Value::Null))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(40)))
            .map_err(|e| (0i64, e.to_string(), Value::Null))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(40)))
            .map_err(|e| (0i64, e.to_string(), Value::Null))?;
        let payload = body.as_ref().map(|v| v.to_string()).unwrap_or_default();
        let routed_path = self.routed_path(path);
        let mut req = format!(
            "{method} {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: application/json\r\n{}",
            self.addr,
            self.token(),
            client_header_block()
        );
        if body.is_some() {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            ));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(payload.as_bytes()))
            .map_err(|e| (0i64, format!("write: {e}"), Value::Null))?;
        let raw = read_http_capped(&stream, MAX_HTTP_RESPONSE_BYTES)
            .map_err(|e| (0i64, e, Value::Null))?;
        if let Some(cancellation) = cancellation { cancellation.check().map_err(|error| (0, error, Value::Null))?; }
        parse_envelope_detailed(&String::from_utf8_lossy(&raw))
    }

    pub fn request_detailed_retry(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, (i64, String, Value)> {
        const RETRY_DELAYS_MS: [u64; 2] = [500, 1500];
        let mut attempt = 0usize;
        let mut refreshed = false;
        loop {
            match self.request_detailed(method, path, body.clone()) {
                Ok(value) => return Ok(value),
                Err((code, msg, details)) => {
                    if (msg.starts_with("HTTP 401") || code == 40101) && !refreshed {
                        refreshed = true;
                        if self.refresh_token() {
                            continue;
                        }
                    }
                    let network = code == 0
                        && (msg.starts_with("connect ")
                            || msg.starts_with("read:")
                            || msg.starts_with("write:"));
                    if network {
                        if let Some(delay) = RETRY_DELAYS_MS.get(attempt) {
                            attempt += 1;
                            std::thread::sleep(Duration::from_millis(*delay));
                            continue;
                        }
                    }
                    return Err((code, msg, details));
                }
            }
        }
    }

    pub fn request_bytes_post(&self, path: &str, body: Option<&Value>) -> Result<Vec<u8>, String> {
        self.request_bytes_post_timeout(path, body, 120)
    }

    pub fn request_bytes_post_timeout(
        &self,
        path: &str,
        body: Option<&Value>,
        timeout_secs: u64,
    ) -> Result<Vec<u8>, String> {
        let (mut stream, _lifecycle_registration) = self.connect_lifecycle(timeout_secs)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(timeout_secs)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(timeout_secs)))
            .map_err(|e| e.to_string())?;
        let payload = body.map(|v| v.to_string()).unwrap_or_default();
        let routed_path = self.routed_path(path);
        let mut req = format!(
            "POST {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: */*\r\n{}",
            self.addr,
            self.token(),
            client_header_block()
        );
        if body.is_some() {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                payload.len()
            ));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(payload.as_bytes()))
            .map_err(|e| format!("write: {e}"))?;
        let raw = read_http_capped(&stream, MAX_HTTP_RESPONSE_BYTES)?;
        let head_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "malformed HTTP response".to_string())?;
        let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
        let status: u32 = head
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if !(200..300).contains(&status) {
            let rest = &raw[head_end + 4..];
            let body_text = if head.to_lowercase().contains("transfer-encoding: chunked") {
                dechunk_bytes(rest)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
            } else {
                String::from_utf8_lossy(rest).into_owned()
            };
            let code = serde_json::from_str::<Value>(&body_text)
                .ok()
                .and_then(|v| v.get("code").and_then(Value::as_i64))
                .unwrap_or(status as i64);
            let msg = serde_json::from_str::<Value>(&body_text)
                .ok()
                .and_then(|v| v.get("msg").and_then(Value::as_str).map(|s| s.to_string()))
                .unwrap_or_default();
            return Err(format!("api code {code}: {msg}"));
        }
        let head_lower = head.to_lowercase();
        if let Some(ct) = head_lower
            .lines()
            .find_map(|l| l.strip_prefix("content-type:"))
            .map(|v| v.trim())
        {
            if !ct.starts_with("application/zip") {
                return Err(format!("expected application/zip, received {ct}"));
            }
        }
        let rest = &raw[head_end + 4..];
        if head.to_lowercase().contains("transfer-encoding: chunked") {
            dechunk_bytes(rest)
        } else {
            Ok(rest.to_vec())
        }
    }

    pub fn request_raw(
        &self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        self.refresh_token();
        let (mut stream, _lifecycle_registration) = self.connect_lifecycle(120)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(120)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(120)))
            .map_err(|e| e.to_string())?;
        let routed_path = self.routed_path(path);
        let mut req = format!(
            "{method} {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\n{}",
            self.addr,
            self.token(),
            client_header_block()
        );
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        if !body.is_empty() || method != "GET" {
            req.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(body))
            .map_err(|e| format!("write: {e}"))?;
        let raw = read_http_capped(&stream, MAX_HTTP_RESPONSE_BYTES)?;
        let head_end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or_else(|| "malformed HTTP response".to_string())?;
        let head = String::from_utf8_lossy(&raw[..head_end]).to_string();
        let status: u32 = head
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let resp_headers: Vec<(String, String)> = head
            .lines()
            .skip(1)
            .filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())))
            .collect();
        let rest = &raw[head_end + 4..];
        let bytes = if head.to_lowercase().contains("transfer-encoding: chunked") {
            dechunk_bytes(rest)?
        } else {
            rest.to_vec()
        };
        Ok((status as u16, resp_headers, bytes))
    }

    pub fn request_multipart(
        &self,
        path: &str,
        field: &str,
        filename: &str,
        content_type: &str,
        bytes: &[u8],
    ) -> Result<Value, String> {
        self.request_multipart_timed(path, field, filename, content_type, bytes, Some(Duration::from_secs(120)), None)
    }

    pub fn request_multipart_unbounded(&self, path: &str, field: &str, filename: &str, content_type: &str, bytes: &[u8]) -> Result<Value, String> {
        self.request_multipart_timed(path, field, filename, content_type, bytes, None, None)
    }

    pub fn request_multipart_cancellable(&self, path: &str, field: &str, filename: &str, content_type: &str, bytes: &[u8], cancellation: &HttpCancellation) -> Result<Value, String> {
        self.request_multipart_timed(path, field, filename, content_type, bytes, None, Some(cancellation))
    }

    fn request_multipart_timed(&self, path: &str, field: &str, filename: &str, content_type: &str, bytes: &[u8], timeout: Option<Duration>, cancellation: Option<&HttpCancellation>) -> Result<Value, String> { 
        if field.chars().any(|ch| ch.is_control() || ch == '"') || content_type.chars().any(char::is_control) {
            return Err("Invalid multipart metadata".to_string());
        }
        self.refresh_token();
        let boundary = format!("----kimi-gpui-{}", random_hex16());
        let safe_name: String = filename.chars().filter(|ch| !ch.is_control()).map(|ch| if ch == '"' { '\'' } else { ch }).collect();
        let mut payload: Vec<u8> = Vec::new();
        payload.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{safe_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        payload.extend_from_slice(bytes);
        payload.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        if let Some(lifecycle) = self.lifecycle() { lifecycle.check()?; }
        let connect_timeout = timeout.unwrap_or(Duration::from_secs(40));
        let (mut stream, _lifecycle_registration) = match cancellation {
            Some(cancellation) => {
                let stream = cancellation.connect(&self.addr, connect_timeout)?;
                let registration = self.lifecycle().map(|lifecycle| lifecycle.register(&stream)).transpose()?;
                (stream, registration)
            }
            None => self.connect_lifecycle(connect_timeout.as_secs())?,
        };
        let _registration = cancellation.map(|cancellation| cancellation.register(&stream)).transpose()?;
        stream.set_read_timeout(timeout).map_err(|e| e.to_string())?;
        stream.set_write_timeout(timeout).map_err(|e| e.to_string())?;
        let routed_path = self.routed_path(path);
        let req = format!(
            "POST {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: application/json\r\n{}Content-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\n\r\n",
            self.addr,
            self.token(),
            client_header_block(),
            payload.len()
        );
        stream
            .write_all(req.as_bytes())
            .and_then(|_| stream.write_all(&payload))
            .map_err(|e| format!("write: {e}"))?;
        let raw = read_http_capped(&stream, MAX_HTTP_RESPONSE_BYTES)?;
        parse_envelope(&String::from_utf8_lossy(&raw))
    }
}

impl Http {
    pub fn request_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        self.request_binary(path, HttpBinaryOptions::default(), &HttpCancellation::default()).map(|response| response.bytes)
    }
}

impl Http {
    pub fn remember_session_host(&self, session_id: &str, host_id: &str) {
        if session_id.is_empty() {
            return;
        }
        let mut guard = match self.session_hosts.lock() {
            Ok(g) => g,
            Err(p) => p.into_inner(),
        };
        if host_id.is_empty() {
            guard.remove(session_id);
        } else {
            guard.insert(session_id.to_string(), host_id.to_string());
        }
    }
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

pub fn detailed_error_string(code: i64, msg: &str) -> String {
    if code == 0 || msg.starts_with("HTTP ") {
        msg.to_string()
    } else {
        format!("api code {code}: {msg}")
    }
}

pub fn occupied_holder_display(details: &Value) -> String {
    details
        .get("holder")
        .and_then(|h| {
            h.get("clientDisplayName")
                .or_else(|| h.get("client_display_name"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .to_string()
}

pub fn is_already_resolved_error(e: &str) -> bool {
    e.contains("api code 40902")
        || e.contains("\"code\":40902")
        || e.contains("\"code\": 40902")
}

pub fn backend_exe() -> PathBuf {
    if let Ok(exe) = std::env::var("KIMI_DESKTOP_BACKEND_EXE") {
        if !exe.is_empty() {
            return PathBuf::from(exe);
        }
    }
    let rel = if cfg!(windows) { "apps/desktop/build/backend/kimi-desktop-backend.exe" } else { "apps/desktop/build/backend/kimi-desktop-backend" };
    let mut fallback: Option<PathBuf> = None;
    if let Ok(current) = std::env::current_exe() {
        for anc in current.ancestors() {
            let cand = anc.join(rel);
            if fallback.is_none() {
                fallback = Some(cand.clone());
            }
            if cand.exists() {
                return cand;
            }
        }
    }
    fallback.unwrap_or_else(|| PathBuf::from(rel))
}

pub fn new_request_id() -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let encode = |mut value: u64, length: usize| -> String {
        let mut out = String::with_capacity(length);
        for _ in 0..length {
            out.push(ALPHABET[(value % 32) as usize] as char);
            value /= 32;
        }
        out.chars().rev().collect()
    };
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let mut random = [0u8; 16];
    let _ = getrandom::fill(&mut random);
    let tail: String = random
        .iter()
        .map(|b| ALPHABET[(*b % 32) as usize] as char)
        .collect();
    format!("{}{}", encode(millis, 10), tail)
}

pub fn kimi_client_id() -> String {
    static CLIENT_ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CLIENT_ID
        .get_or_init(|| {
            let path = kimi_home().join("desktop-client-id");
            if let Ok(text) = std::fs::read_to_string(&path) {
                let id = text.trim().to_string();
                if !id.is_empty() {
                    return id;
                }
            }
            let id = format!("{}-{}", random_hex16(), random_hex16());
            let _ = std::fs::write(&path, &id);
            id
        })
        .clone()
}

pub const HTTP_ULID_ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
pub const HTTP_BODY_PREVIEW_LIMIT: usize = 500;
pub const HTTP_ERROR_ENVELOPE_MAX_BYTES: usize = 64 * 1024;

pub fn append_query(params: &mut Vec<(String, String)>, query: &[(&str, &str)]) {
    for (k, v) in query {
        if !v.is_empty() {
            params.push(((*k).to_string(), (*v).to_string()));
        }
    }
}

pub fn timeout_signal(timeout_ms: u64) -> std::time::Duration {
    std::time::Duration::from_millis(timeout_ms)
}

pub fn combined_signal(timeout_ms: u64, caller_aborted: bool) -> (std::time::Duration, bool) {
    (timeout_signal(timeout_ms), caller_aborted)
}

pub fn encode_base32(mut value: u64, length: usize) -> String {
    let mut out = vec!['0'; length];
    for i in (0..length).rev() {
        out[i] = HTTP_ULID_ALPHABET[(value % 32) as usize] as char;
        value /= 32;
    }
    out.into_iter().collect()
}

pub fn random_base32(length: usize) -> String {
    let mut bytes = vec![0u8; length];
    let _ = getrandom::fill(&mut bytes);
    bytes
        .into_iter()
        .map(|b| HTTP_ULID_ALPHABET[(b % 32) as usize] as char)
        .collect()
}

pub fn create_request_id() -> String {
    new_request_id()
}

pub fn describe_form_data(fields: &[(&str, &str)]) -> Value {
    let arr: Vec<Value> = fields
        .iter()
        .map(|(field, value)| serde_json::json!({ "field": field, "value": value }))
        .collect();
    serde_json::json!({ "formData": arr })
}

pub fn read_response_preview(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    if text.chars().count() > HTTP_BODY_PREVIEW_LIMIT {
        let prefix: String = text.chars().take(HTTP_BODY_PREVIEW_LIMIT).collect();
        Some(format!("{prefix}..."))
    } else {
        Some(text.to_string())
    }
}

pub fn read_json_with_limit(bytes: &[u8]) -> Option<Value> {
    if bytes.is_empty() || bytes.len() > HTTP_ERROR_ENVELOPE_MAX_BYTES {
        return None;
    }
    serde_json::from_slice(bytes).ok()
}

pub fn is_error_envelope(value: &Value, request_id: &str) -> bool {
    let code = value.get("code").and_then(Value::as_i64);
    let msg = value.get("msg").and_then(Value::as_str);
    let data_is_null = value.get("data").map(Value::is_null).unwrap_or(false);
    let rid = value.get("request_id").and_then(Value::as_str);
    matches!(code, Some(c) if c != 0) && msg.is_some() && data_is_null && rid == Some(request_id)
}

pub fn trace_request_headers(headers: &std::collections::BTreeMap<String, String>) -> std::collections::BTreeMap<String, String> {
    let mut copy = headers.clone();
    if copy.contains_key("Authorization") {
        copy.insert("Authorization".to_string(), "Bearer ***".to_string());
    }
    copy
}

pub fn trace_response_headers(headers: &[(String, String)]) -> std::collections::BTreeMap<String, String> {
    headers.iter().cloned().collect()
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    fn loopback() -> (TcpListener, Http) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = Http {
            addr: listener.local_addr().unwrap().to_string(),
            token: Arc::new(std::sync::Mutex::new("old-token".to_string())),
            token_from_file: false,
            host_router: hostRouting::HostRouter::default(),
            session_hosts: Default::default(),
            ws_hosts: Default::default(),
        };
        (listener, http)
    }

    fn accept(listener: &TcpListener) -> TcpStream {
        let started = std::time::Instant::now();
        loop {
            match listener.accept() {
                Ok((stream, _)) => return stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(started.elapsed() < Duration::from_secs(5), "no HTTP connection");
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("accept: {error}"),
            }
        }
    }

    fn headers(stream: &mut TcpStream) -> String {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = BufReader::new(stream);
        let mut text = String::new();
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" { break; }
            text.push_str(&line);
        }
        text
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellation_before_connect_opens_no_socket() {
        let (listener, http) = loopback();
        listener.set_nonblocking(true).unwrap();
        let cancellation = HttpCancellation::default();
        cancellation.cancel();
        assert_eq!(http.request_timeout_cancellable("GET", "/probe", None, 120, &cancellation), Err("HTTP request cancelled".into()));
        assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellation_between_connect_and_registration_shuts_down_socket() {
        let (listener, http) = loopback();
        let cancellation = HttpCancellation::default();
        let stream = cancellation.connect(&http.addr, Duration::from_secs(2)).unwrap();
        let mut peer = accept(&listener);
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        cancellation.cancel();
        assert!(cancellation.register(&stream).is_err());
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellation_before_response_reader_clone_closes_both_sides() {
        let (listener, http) = loopback();
        let cancellation = HttpCancellation::default();
        let stream = cancellation.connect(&http.addr, Duration::from_secs(2)).unwrap();
        let registration = cancellation.register(&stream).unwrap();
        let mut peer = accept(&listener);
        stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        cancellation.cancel();
        assert!(cancellation.lock().streams.is_empty());
        assert_eq!(read_http_capped(&stream, 1).unwrap(), Vec::<u8>::new());
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        drop(registration);
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellation_interrupts_response_read_without_dropping_request_owner() {
        let (listener, http) = loopback();
        let cancellation = HttpCancellation::default();
        let worker_cancellation = cancellation.clone();
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let worker = scope.spawn(move || {
                let result = http.request_timeout_cancellable("GET", "/probe", None, 120, &worker_cancellation);
                result_tx.send(result).unwrap();
            });
            let mut peer = accept(&listener);
            assert!(headers(&mut peer).starts_with("GET /probe HTTP/1.1\r\n"));
            cancellation.cancel();
            assert_eq!(
                result_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
                Err("HTTP request cancelled".to_string()),
            );
            assert!(cancellation.lock().streams.is_empty());
            assert_eq!(peer.read(&mut [0]).unwrap(), 0);
            worker.join().unwrap();
        });
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellation_during_auth_refresh_prevents_retry_connection() {
        let (listener, http) = loopback();
        let retry_listener = listener.try_clone().unwrap();
        let server = std::thread::spawn(move || {
            let mut stream = accept(&listener);
            assert!(headers(&mut stream).contains("Authorization: Bearer old-token\r\n"));
            stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let cancellation = HttpCancellation::default();
        let result = http.request_timeout_with_cancellation(
            "GET", "/probe", None, 2, &[], Some(&cancellation), || {
                *http.token.lock().unwrap() = "fresh-token".into();
                cancellation.cancel();
                true
            },
        );
        assert_eq!(result, Err("HTTP request cancelled".into()));
        server.join().unwrap();
        retry_listener.set_nonblocking(true).unwrap();
        assert!(matches!(retry_listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancellable_request_preserves_auth_refresh_retry() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            let mut first = accept(&listener);
            assert!(headers(&mut first).contains("Authorization: Bearer old-token\r\n"));
            first.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            drop(first);
            let mut second = accept(&listener);
            assert!(headers(&mut second).contains("Authorization: Bearer fresh-token\r\n"));
            let body = json!({ "code": 0, "data": { "ok": true } }).to_string();
            write!(second, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        });
        let cancellation = HttpCancellation::default();
        let result = http.request_timeout_with_cancellation(
            "GET", "/probe", None, 2, &[], Some(&cancellation), || {
                *http.token.lock().unwrap() = "fresh-token".into();
                true
            },
        ).unwrap();
        assert_eq!(result["ok"], true);
        assert!(cancellation.lock().streams.is_empty());
        server.join().unwrap();
    }
}
