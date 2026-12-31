//! Port of `apps/desktop/src/backend/browser/browser-test-endpoint.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-test-endpoint.ts";
pub const TS_LINES: usize = 55;

pub trait BrowserTestHost: Send + Sync {
    fn run(&self, session_id: &str, args: Value, signal: &AtomicBool, image_max_edge_px: u32) -> Result<Value, String>;
}

pub trait BrowserImageLimits: Send + Sync {
    fn max_edge_px(&self) -> u32;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestHttpResponse {
    pub status: u16,
    pub content_type: Option<&'static str>,
    pub body: String,
}

impl TestHttpResponse {
    fn text(status: u16, body: &str) -> Self { Self { status, content_type: None, body: body.to_string() } }
    fn json(status: u16, body: String) -> Self { Self { status, content_type: Some("application/json"), body } }
    pub fn reason(&self) -> &'static str {
        match self.status { 200 => "OK", 401 => "Unauthorized", 404 => "Not Found", _ => "Internal Server Error" }
    }
}

pub fn authorize(method: &str, url: &str, authorization: Option<&str>, token: &str) -> Option<TestHttpResponse> {
    if method != "POST" || url != "/run" {
        return Some(TestHttpResponse::text(404, "not found"));
    }
    if authorization != Some(&format!("Bearer {token}")) {
        return Some(TestHttpResponse::text(401, "unauthorized"));
    }
    None
}

pub fn handle_run_request(host: &dyn BrowserTestHost, token: &str, method: &str, url: &str, authorization: Option<&str>, body: &str, image_max_edge_px: u32) -> TestHttpResponse {
    if let Some(response) = authorize(method, url, authorization, token) {
        return response;
    }
    let parsed: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(error) => return TestHttpResponse::json(500, json!({ "error": error.to_string() }).to_string()),
    };
    let Some(session_id) = parsed.get("sessionId").and_then(Value::as_str) else {
        return TestHttpResponse::json(500, json!({ "error": "TypeError: invalid sessionId" }).to_string());
    };
    let args = parsed.get("args").cloned().unwrap_or(Value::Null);
    let abort = AtomicBool::new(false);
    match host.run(session_id, args, &abort, image_max_edge_px) {
        Ok(result) => TestHttpResponse::json(200, result.to_string()),
        Err(error) => TestHttpResponse::json(500, json!({ "error": error }).to_string()),
    }
}

pub struct BrowserTestEndpoint {
    url: String,
    shutdown: Arc<AtomicBool>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl BrowserTestEndpoint {
    pub fn url(&self) -> &str { &self.url }
    pub fn close(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.url.trim_start_matches("http://").split('/').next().unwrap_or("127.0.0.1:0"));
        if let Some(handle) = self.handle.lock().unwrap().take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BrowserTestEndpoint {
    fn drop(&mut self) { self.close(); }
}

fn read_body(stream: &mut TcpStream, buffer: &mut Vec<u8>, header_end: usize, content_length: usize) -> Option<String> {
    let mut chunk = [0u8; 4096];
    while buffer.len() < header_end + content_length {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let body_end = (header_end + content_length).min(buffer.len());
    Some(String::from_utf8_lossy(&buffer[header_end..body_end]).to_string())
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Option<String>, String)> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 { return None; }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(pos) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buffer.len() > 1_048_576 { return None; }
    }
    let headers_text = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut lines = headers_text.split("\r\n");
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_string();
    let url = request_line.next()?.to_string();
    let mut content_length = 0usize;
    let mut authorization = None;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") { content_length = value.trim().parse().unwrap_or(0); }
            if name.eq_ignore_ascii_case("authorization") { authorization = Some(value.trim().to_string()); }
        }
    }
    let body = read_body(stream, &mut buffer, header_end, content_length)?;
    Some((method, url, authorization, body))
}

pub fn start_browser_test_endpoint(host: Arc<dyn BrowserTestHost>, token: String, image_limits: Arc<dyn BrowserImageLimits>) -> Result<BrowserTestEndpoint, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let shutdown = Arc::new(AtomicBool::new(false));
    let shutdown_thread = shutdown.clone();
    let handle = std::thread::spawn(move || {
        while !shutdown_thread.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream.set_nonblocking(false).ok();
                    let Some((method, url, authorization, body)) = read_http_request(&mut stream) else { continue; };
                    let response = handle_run_request(&*host, &token, &method, &url, authorization.as_deref(), &body, image_limits.max_edge_px());
                    let content_type = response.content_type.map(|ct| format!("Content-Type: {ct}\r\n")).unwrap_or_default();
                    let wire = format!("HTTP/1.1 {} {}\r\n{content_type}Content-Length: {}\r\nConnection: close\r\n\r\n{}", response.status, response.reason(), response.body.len(), response.body);
                    let _ = stream.write_all(wire.as_bytes());
                    let _ = stream.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => break,
            }
        }
    });
    Ok(BrowserTestEndpoint { url: format!("http://127.0.0.1:{port}/run"), shutdown, handle: Mutex::new(Some(handle)) })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Host;
    impl BrowserTestHost for Host {
        fn run(&self, session_id: &str, args: Value, _: &AtomicBool, edge: u32) -> Result<Value, String> {
            if session_id == "fail" { return Err("boom".into()); }
            Ok(json!({ "sessionId": session_id, "args": args, "edge": edge }))
        }
    }
    struct Limits;
    impl BrowserImageLimits for Limits { fn max_edge_px(&self) -> u32 { 2048 } }

    #[core::prelude::v1::test]
    fn handles_http_protocol_and_real_roundtrip() {
        assert_eq!(handle_run_request(&Host, "tok", "GET", "/run", Some("Bearer tok"), "", 1).status, 404);
        assert_eq!(handle_run_request(&Host, "tok", "POST", "/x", Some("Bearer tok"), "", 1).status, 404);
        assert_eq!(handle_run_request(&Host, "tok", "POST", "/run", Some("Bearer bad"), "", 1).status, 401);
        let ok = handle_run_request(&Host, "tok", "POST", "/run", Some("Bearer tok"), r#"{"sessionId":"s","args":{"a":1}}"#, 1024);
        assert_eq!(ok.status, 200);
        assert_eq!(serde_json::from_str::<Value>(&ok.body).unwrap()["edge"], 1024);
        let fail = handle_run_request(&Host, "tok", "POST", "/run", Some("Bearer tok"), r#"{"sessionId":"fail"}"#, 1);
        assert_eq!(fail.status, 500);
        assert!(fail.body.contains("boom"));
        let endpoint = start_browser_test_endpoint(Arc::new(Host), "tok".into(), Arc::new(Limits)).unwrap();
        let address = endpoint.url().trim_start_matches("http://").trim_end_matches("/run");
        let mut stream = TcpStream::connect(address).unwrap();
        let body = r#"{"sessionId":"live","args":null}"#;
        write!(stream, "POST /run HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer tok\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("2048"));
        endpoint.close();
    }
}