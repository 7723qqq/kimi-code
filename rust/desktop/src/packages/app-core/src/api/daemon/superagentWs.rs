//! Port of packages/app-core/src/api/daemon/superagentWs.ts.
//! Mirrors the observable protocol helpers; socket ownership itself stays in
//! the desktop transport layer.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::ws::{ws_connect_path, ws_send_text, ws_write_frame, WsReadError, WsReader};

pub const WS_BEARER_PROTOCOL_PREFIX: &str = "kimi-code.bearer.";
pub const HEARTBEAT_INTERVAL_MS: u64 = 10_000;
pub const RECONNECT_BASE_DELAY_MS: u64 = 1_000;
pub const RECONNECT_MAX_DELAY_MS: u64 = 30_000;
pub const DEFAULT_UNAVAILABLE_CODE: f64 = 40423.0;

pub fn ws_bearer_protocols(token: Option<&str>) -> Option<Vec<String>> {
    token.map(|token| vec![format!("{WS_BEARER_PROTOCOL_PREFIX}{token}")])
}

pub fn reconnect_delay_ms(attempts: u32) -> u64 {
    let factor = 1u64.checked_shl(attempts).unwrap_or(u64::MAX);
    RECONNECT_BASE_DELAY_MS
        .saturating_mul(factor)
        .min(RECONNECT_MAX_DELAY_MS)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReconnectBackoff {
    attempts: u32,
}

impl ReconnectBackoff {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// `ws.onopen` resets the attempt counter.
    pub fn on_open(&mut self) {
        self.attempts = 0;
    }

    /// `scheduleReconnect`: delay is computed from the current attempts value,
    /// then attempts is incremented.
    pub fn next_delay_ms(&mut self) -> u64 {
        let delay = reconnect_delay_ms(self.attempts);
        self.attempts = self.attempts.saturating_add(1);
        delay
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SuperAgentFrameRoute {
    Snapshot(Value),
    Attention(Value),
    Unavailable(f64),
    Ignore,
}

/// Mirrors the `ws.onmessage` dispatch block. JSON parse failures and `null`
/// frames are errors (TS throws reading `.type` on null).
pub fn route_super_agent_frame(raw: &str) -> Result<SuperAgentFrameRoute, String> {
    let parsed: Value = serde_json::from_str(raw).map_err(|error| error.to_string())?;
    if parsed.is_null() {
        return Err("Cannot read properties of null".to_string());
    }
    let Some(object) = parsed.as_object() else {
        return Ok(SuperAgentFrameRoute::Ignore);
    };
    let frame_type = object.get("type").and_then(Value::as_str);
    match frame_type {
        Some("superagent.snapshot") => {
            if let Some(data) = object.get("data") {
                return Ok(SuperAgentFrameRoute::Snapshot(data.clone()));
            }
        }
        Some("superagent.attention") => {
            if let Some(data) = object.get("data") {
                return Ok(SuperAgentFrameRoute::Attention(data.clone()));
            }
        }
        Some("superagent.unavailable") => {
            let code = object
                .get("code")
                .and_then(Value::as_f64)
                .unwrap_or(DEFAULT_UNAVAILABLE_CODE);
            return Ok(SuperAgentFrameRoute::Unavailable(code));
        }
        _ => {}
    }
    Ok(SuperAgentFrameRoute::Ignore)
}

#[derive(Default)]
pub struct SuperAgentSocketHandlers {
    pub on_snapshot: Option<Arc<dyn Fn(Value) + Send + Sync>>,
    pub on_attention: Option<Arc<dyn Fn(Value) + Send + Sync>>,
    pub on_unavailable: Option<Arc<dyn Fn(f64) + Send + Sync>>,
    pub on_error: Option<Arc<dyn Fn(String) + Send + Sync>>,
}

impl Clone for SuperAgentSocketHandlers {
    fn clone(&self) -> Self {
        Self {
            on_snapshot: self.on_snapshot.clone(),
            on_attention: self.on_attention.clone(),
            on_unavailable: self.on_unavailable.clone(),
            on_error: self.on_error.clone(),
        }
    }
}

#[derive(Clone)]
pub struct SuperAgentSocketOptions {
    pub ws_url: String,
    pub token: Option<String>,
    pub handlers: SuperAgentSocketHandlers,
}

pub fn parse_ws_addr_and_path(ws_url: &str) -> Result<(String, String), String> {
    let rest = ws_url
        .strip_prefix("wss://")
        .or_else(|| ws_url.strip_prefix("ws://"))
        .or_else(|| ws_url.strip_prefix("https://"))
        .or_else(|| ws_url.strip_prefix("http://"))
        .unwrap_or(ws_url);
    let (host, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/api/v1/superagent/events"),
    };
    if host.is_empty() {
        return Err(format!("invalid superagent ws url: {ws_url}"));
    }
    let addr = if host.contains(':') {
        host.to_string()
    } else if ws_url.starts_with("wss://") || ws_url.starts_with("https://") {
        format!("{host}:443")
    } else {
        format!("{host}:80")
    };
    Ok((addr, path.to_string()))
}

pub struct SuperAgentSocket {
    opts: SuperAgentSocketOptions,
    closed: Arc<AtomicBool>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl SuperAgentSocket {
    pub fn new(opts: SuperAgentSocketOptions) -> Self {
        Self {
            opts,
            closed: Arc::new(AtomicBool::new(false)),
            handle: Mutex::new(None),
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn connect(&self) {
        if self.closed.load(Ordering::SeqCst) {
            return;
        }
        let mut slot = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        let closed = self.closed.clone();
        let opts = self.opts.clone();
        let handle = std::thread::spawn(move || {
            let mut backoff = ReconnectBackoff::new();
            let (addr, path) = match parse_ws_addr_and_path(&opts.ws_url) {
                Ok(pair) => pair,
                Err(err) => {
                    if let Some(cb) = &opts.handlers.on_error {
                        cb(err);
                    }
                    return;
                }
            };
            while !closed.load(Ordering::SeqCst) {
                let token = opts.token.as_deref().unwrap_or("");
                let (reader, mut writer) = match ws_connect_path(&addr, token, &path) {
                    Ok(pair) => pair,
                    Err(err) => {
                        if let Some(cb) = &opts.handlers.on_error {
                            cb(err);
                        }
                        let delay = backoff.next_delay_ms();
                        sleep_until_closed(&closed, delay);
                        continue;
                    }
                };
                backoff.on_open();
                let mut ws_reader = WsReader::new(reader);
                let mut last_ping = Instant::now();
                'read: loop {
                    if closed.load(Ordering::SeqCst) {
                        let _ = ws_write_frame(&mut writer, 8, &[]);
                        return;
                    }
                    if last_ping.elapsed() >= Duration::from_millis(HEARTBEAT_INTERVAL_MS) {
                        if ws_send_text(&mut writer, r#"{"type":"ping"}"#).is_err() {
                            break 'read;
                        }
                        last_ping = Instant::now();
                    }
                    match ws_reader.next_message() {
                        Ok((1 | 2, payload)) => match String::from_utf8(payload) {
                            Ok(raw) => match route_super_agent_frame(&raw) {
                                Ok(SuperAgentFrameRoute::Snapshot(data)) => {
                                    if let Some(cb) = &opts.handlers.on_snapshot {
                                        cb(data);
                                    }
                                }
                                Ok(SuperAgentFrameRoute::Attention(data)) => {
                                    if let Some(cb) = &opts.handlers.on_attention {
                                        cb(data);
                                    }
                                }
                                Ok(SuperAgentFrameRoute::Unavailable(code)) => {
                                    closed.store(true, Ordering::SeqCst);
                                    if let Some(cb) = &opts.handlers.on_unavailable {
                                        cb(code);
                                    }
                                    let _ = ws_write_frame(&mut writer, 8, &[]);
                                    return;
                                }
                                Ok(SuperAgentFrameRoute::Ignore) => {}
                                Err(err) => {
                                    if let Some(cb) = &opts.handlers.on_error {
                                        cb(err);
                                    }
                                }
                            },
                            Err(err) => {
                                if let Some(cb) = &opts.handlers.on_error {
                                    cb(err.to_string());
                                }
                            }
                        },
                        Ok((9, payload)) => {
                            if ws_write_frame(&mut writer, 0xA, &payload).is_err() {
                                break 'read;
                            }
                        }
                        Ok((8, _)) => break 'read,
                        Ok(_) => {}
                        Err(WsReadError::Idle) => continue 'read,
                        Err(WsReadError::MidFrame) => continue 'read,
                        Err(WsReadError::Io(err)) => {
                            if let Some(cb) = &opts.handlers.on_error {
                                cb(err.to_string());
                            }
                            break 'read;
                        }
                    }
                }
                if !closed.load(Ordering::SeqCst) {
                    let delay = backoff.next_delay_ms();
                    sleep_until_closed(&closed, delay);
                }
            }
        });
        *slot = Some(handle);
    }

    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let handle = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(h) = handle {
            let _ = h.join();
        }
    }
}

impl Drop for SuperAgentSocket {
    fn drop(&mut self) {
        self.close();
    }
}

fn sleep_until_closed(closed: &AtomicBool, total_ms: u64) {
    let mut slept = 0u64;
    while slept < total_ms {
        if closed.load(Ordering::SeqCst) {
            return;
        }
        let step = (total_ms - slept).min(50);
        std::thread::sleep(Duration::from_millis(step));
        slept += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    fn send_server_text(stream: &mut std::net::TcpStream, text: &str) {
        let payload = text.as_bytes();
        let mut frame = Vec::with_capacity(payload.len() + 4);
        frame.push(0x81);
        if payload.len() < 126 {
            frame.push(payload.len() as u8);
        } else {
            frame.push(126);
            frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        frame.extend_from_slice(payload);
        stream.write_all(&frame).unwrap();
        stream.flush().unwrap();
    }

    #[core::prelude::v1::test]
    fn parses_ws_addr_and_path() {
        assert_eq!(
            parse_ws_addr_and_path("ws://127.0.0.1:8787/api/v1/superagent/events"),
            Ok(("127.0.0.1:8787".into(), "/api/v1/superagent/events".into()))
        );
        assert_eq!(
            parse_ws_addr_and_path("wss://example.com/api/v1/superagent/events"),
            Ok(("example.com:443".into(), "/api/v1/superagent/events".into()))
        );
        assert!(parse_ws_addr_and_path("ws:///bad").is_err());
    }

    #[core::prelude::v1::test]
    fn live_socket_delivers_snapshot_attention_and_stops_on_unavailable() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut saw_bearer = false;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line.to_ascii_lowercase().contains("kimi-code.bearer.tok-123") {
                    saw_bearer = true;
                }
                if line == "\r\n" || line == "\n" || line.is_empty() {
                    break;
                }
            }
            assert!(saw_bearer);
            stream
                .write_all(
                    b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n",
                )
                .unwrap();
            send_server_text(&mut stream, r#"{"type":"superagent.snapshot","data":{"paused":false}}"#);
            send_server_text(&mut stream, r#"{"type":"superagent.attention","data":{"count":2}}"#);
            send_server_text(&mut stream, r#"{"type":"superagent.unavailable","code":40423}"#);
        });

        let (tx, rx) = std::sync::mpsc::channel();
        let tx_snap = tx.clone();
        let tx_attn = tx.clone();
        let socket = SuperAgentSocket::new(SuperAgentSocketOptions {
            ws_url: format!("ws://{addr}/api/v1/superagent/events"),
            token: Some("tok-123".into()),
            handlers: SuperAgentSocketHandlers {
                on_snapshot: Some(Arc::new(move |v| {
                    let _ = tx_snap.send(("snap", v));
                })),
                on_attention: Some(Arc::new(move |v| {
                    let _ = tx_attn.send(("attn", v));
                })),
                on_unavailable: Some(Arc::new(move |c| {
                    let _ = tx.send(("unavail", json!(c)));
                })),
                on_error: None,
            },
        });
        socket.connect();

        let e1 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let e2 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let e3 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(e1, ("snap", json!({"paused": false})));
        assert_eq!(e2, ("attn", json!({"count": 2})));
        assert_eq!(e3, ("unavail", json!(40423.0)));
        assert!(socket.is_closed());
        socket.close();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn builds_bearer_protocols_like_ts() {
        assert_eq!(ws_bearer_protocols(None), None);
        assert_eq!(ws_bearer_protocols(Some("")), Some(vec![WS_BEARER_PROTOCOL_PREFIX.to_string()]));
        assert_eq!(
            ws_bearer_protocols(Some("tok")),
            Some(vec!["kimi-code.bearer.tok".to_string()])
        );
    }

    #[core::prelude::v1::test]
    fn computes_exponential_reconnect_delays_with_cap() {
        let mut backoff = ReconnectBackoff::new();
        assert_eq!(backoff.next_delay_ms(), 1_000);
        assert_eq!(backoff.next_delay_ms(), 2_000);
        assert_eq!(backoff.next_delay_ms(), 4_000);
        assert_eq!(backoff.next_delay_ms(), 8_000);
        assert_eq!(backoff.next_delay_ms(), 16_000);
        assert_eq!(backoff.next_delay_ms(), 30_000);
        assert_eq!(backoff.attempts(), 6);
        backoff.on_open();
        assert_eq!(backoff.attempts(), 0);
        assert_eq!(backoff.next_delay_ms(), 1_000);
        assert_eq!(reconnect_delay_ms(100), 30_000);
    }

    #[core::prelude::v1::test]
    fn routes_frames_and_logs_parse_errors() {
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.snapshot","data":{"a":1}}"#),
            Ok(SuperAgentFrameRoute::Snapshot(json!({"a": 1})))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.attention","data":null}"#),
            Ok(SuperAgentFrameRoute::Attention(json!(null)))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.unavailable","code":500}"#),
            Ok(SuperAgentFrameRoute::Unavailable(500.0))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.unavailable"}"#),
            Ok(SuperAgentFrameRoute::Unavailable(40423.0))
        );
        assert_eq!(
            route_super_agent_frame(r#"{"type":"superagent.snapshot"}"#),
            Ok(SuperAgentFrameRoute::Ignore)
        );
        assert_eq!(route_super_agent_frame("[1,2]"), Ok(SuperAgentFrameRoute::Ignore));
        assert!(route_super_agent_frame("not json").is_err());
        assert!(route_super_agent_frame("null").is_err());
    }
}