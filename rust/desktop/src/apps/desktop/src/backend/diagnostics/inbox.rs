//! Port of apps/desktop/src/backend/diagnostics/inbox.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::backend::diagnostics::track::try_send_desktop_event;
use crate::prelude::*;
use std::net::{TcpListener, TcpStream};

pub const TS_SOURCE: &str = "apps/desktop/src/backend/diagnostics/inbox.ts";
pub const MAX_BODY_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct TelemetryInbox {
    pub url: String,
    pub token: String,
    shutdown: Arc<AtomicBool>,
    pub port: u16,
}

pub fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | bytes[i + 2] as u32;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
        out.push(TABLE[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(TABLE[((n >> 6) & 63) as usize] as char);
    }
    out
}

fn write_http(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

fn header_value<'a>(request: &'a str, name: &str) -> Option<&'a str> {
    for line in request.split("\r\n").skip(1) {
        if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case(name) {
                return Some(value.trim());
            }
        }
    }
    None
}

/// Handle one raw HTTP request. Returns (status, JSON body).
pub fn handle_inbox_request(token: &str, raw: &[u8]) -> (u16, String) {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = match text.split_once("\r\n\r\n") {
        Some(pair) => pair,
        None => (text.as_ref(), ""),
    };
    let request_line = head.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    let expected = format!("Bearer {token}");
    if header_value(head, "authorization") != Some(expected.as_str()) {
        return (401, "{\"error\":\"unauthorized\"}".to_string());
    }
    if method != "POST" || path != "/track" {
        return (404, "{\"error\":\"not found\"}".to_string());
    }
    if body.len() > MAX_BODY_BYTES {
        return (500, "{\"error\":\"request body too large\"}".to_string());
    }
    let parsed: Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(e) => {
            return (
                500,
                format!(
                    "{{\"error\":{}}}",
                    serde_json::to_string(&e.to_string()).unwrap_or_default()
                ),
            )
        }
    };
    if let Some(event) = parsed.get("event").and_then(|v| v.as_str()) {
        let properties = parsed.get("properties").cloned();
        try_send_desktop_event(event, properties.as_ref());
    }
    (200, "{\"ok\":true}".to_string())
}

pub fn start_telemetry_inbox() -> Result<TelemetryInbox, String> {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).map_err(|e| e.to_string())?;
    let token = base64url(&seed);
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = shutdown.clone();
    let token_for_thread = token.clone();
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 8192];
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(2000)));
                    loop {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                buf.extend_from_slice(&chunk[..n]);
                                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                                    let head_len = pos + 4;
                                    let head = String::from_utf8_lossy(&buf[..head_len]).to_string();
                                    let content_length = head
                                        .lines()
                                        .find_map(|l| {
                                            let (k, v) = l.split_once(':')?;
                                            if k.trim().eq_ignore_ascii_case("content-length") {
                                                v.trim().parse::<usize>().ok()
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or(0);
                                    if buf.len() >= head_len + content_length {
                                        break;
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    let (status, body) = handle_inbox_request(&token_for_thread, &buf);
                    let status_text = match status {
                        200 => "200 OK",
                        401 => "401 Unauthorized",
                        404 => "404 Not Found",
                        _ => "500 Internal Server Error",
                    };
                    write_http(&mut stream, status_text, &body);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });
    Ok(TelemetryInbox {
        url: format!("http://127.0.0.1:{port}"),
        token,
        shutdown,
        port,
    })
}

impl TelemetryInbox {
    pub fn close(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn base64url_matches_expected_encoding() {
        assert_eq!(base64url(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
    }

    #[core::prelude::v1::test]
    fn inbox_rejects_missing_auth_and_accepts_track() {
        let _guard = crate::apps::desktop::src::backend::diagnostics::track::test_lock();
        let req = "POST /track HTTP/1.1\r\nhost: x\r\n\r\n{\"event\":\"e\"}";
        assert_eq!(handle_inbox_request("tok", req.as_bytes()).0, 401);
        let req = "POST /track HTTP/1.1\r\nauthorization: Bearer tok\r\n\r\n{\"event\":\"e\"}";
        assert_eq!(
            handle_inbox_request("tok", req.as_bytes()),
            (200, "{\"ok\":true}".to_string())
        );
        let req = "GET /track HTTP/1.1\r\nauthorization: Bearer tok\r\n\r\n";
        assert_eq!(handle_inbox_request("tok", req.as_bytes()).0, 404);
    }
}