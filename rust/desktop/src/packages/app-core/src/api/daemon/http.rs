//! HTTP transport of the KAP daemon API (daemon/http.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::hostRouting;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub const MAX_HTTP_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DECHUNKED_BYTES: usize = 64 * 1024 * 1024;




pub fn client_header_block() -> String {
    format!(
        "X-Request-Id: {}\r\nX-Kimi-Client-Id: {}\r\nX-Kimi-Client-Name: kimi-code-desktop\r\nX-Kimi-Client-Version: {}\r\nX-Kimi-Client-Ui-Mode: desktop\r\n",
        new_request_id(),
        kimi_client_id(),
        env!("CARGO_PKG_VERSION")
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
        let first = self.request_timeout_inner(method, path, &body, timeout_secs, allow_codes);
        match first {
            Err(e)
                if (e.starts_with("HTTP 401") || e.starts_with("api code 40101"))
                    && self.refresh_token() =>
            {
                self.request_timeout_inner(method, path, &body, timeout_secs, allow_codes)
            }
            other => other,
        }
    }

    pub fn request_timeout_inner(
        &self,
        method: &str,
        path: &str,
        body: &Option<Value>,
        timeout_secs: u64,
        allow_codes: &[i64],
    ) -> Result<Value, String> {
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(timeout_secs)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(timeout_secs)))
            .map_err(|e| e.to_string())?;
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
        self.refresh_token();
        let mut stream = TcpStream::connect(&self.addr)
            .map_err(|e| (0i64, format!("connect {}: {e}", self.addr), Value::Null))?;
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
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?;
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
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?;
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
        self.refresh_token();
        let boundary = format!("----kimi-gpui-{}", random_hex16());
        let safe_name = filename.replace('"', "'");
        let mut payload: Vec<u8> = Vec::new();
        payload.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{field}\"; filename=\"{safe_name}\"\r\nContent-Type: {content_type}\r\n\r\n"
            )
            .as_bytes(),
        );
        payload.extend_from_slice(bytes);
        payload.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(120)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(120)))
            .map_err(|e| e.to_string())?;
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
        self.refresh_token();
        let mut stream =
            TcpStream::connect(&self.addr).map_err(|e| format!("connect {}: {e}", self.addr))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(60)))
            .map_err(|e| e.to_string())?;
        let routed_path = self.routed_path(path);
        let req = format!(
            "GET {routed_path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nConnection: close\r\nAccept: */*\r\n{}\r\n",
            self.addr,
            self.token(),
            client_header_block()
        );
        stream
            .write_all(req.as_bytes())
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
            return Err(format!("HTTP {status}"));
        }
        let rest = &raw[head_end + 4..];
        let body = if head.to_lowercase().contains("transfer-encoding: chunked") {
            dechunk_bytes(rest)?
        } else {
            rest.to_vec()
        };
        if head.to_lowercase().contains("content-type: application/json") && body.len() <= 64 * 1024 {
            if let Ok(value) = serde_json::from_slice::<Value>(&body) {
                let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
                if code != 0 && value.get("data").is_some_and(Value::is_null) {
                    return Err(format!(
                        "api code {code}: {}",
                        value.get("msg").and_then(Value::as_str).unwrap_or("")
                    ));
                }
            }
        }
        Ok(body)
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
    let rel = "apps/desktop/build/backend/kimi-desktop-backend.exe";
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
