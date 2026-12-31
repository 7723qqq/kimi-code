//! Port of `apps/desktop/src/main/server/server-log.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{Map, Value};

pub const TS_SOURCE: &str = "apps/desktop/src/main/server/server-log.ts";
pub const TS_LINES: usize = 67;

pub const TS_FUNCTIONS: &[&str] = &[
    "serverLogPayload",
    "createServerLogStream",
    "createDesktopServerLogger",
];

pub const PINO_WARN: f64 = 40.0;
pub const PINO_ERROR: f64 = 50.0;
pub const ENVELOPE_KEYS: &[&str] = &["level", "time", "msg", "name", "pid", "hostname", "v"];

#[derive(Clone, Debug, PartialEq)]
pub struct ServerLogPayload {
    pub level: String,
    pub message: String,
    pub detail: Option<Map<String, Value>>,
}

pub fn server_log_payload(chunk: &str) -> Option<ServerLogPayload> {
    let record: Value = serde_json::from_str(chunk).ok()?;
    let Value::Object(fields) = record else { return None };
    let level = fields.get("level")?.as_f64()?;
    if level < PINO_WARN {
        return None;
    }
    let mut detail = Map::new();
    for (key, value) in &fields {
        if !ENVELOPE_KEYS.contains(&key.as_str()) {
            detail.insert(key.clone(), value.clone());
        }
    }
    let message = match fields.get("msg").and_then(Value::as_str) {
        Some(text) if !text.is_empty() => text.to_string(),
        _ => "(no message)".to_string(),
    };
    Some(ServerLogPayload {
        level: if level >= PINO_ERROR { "error".to_string() } else { "warn".to_string() },
        message,
        detail: if detail.is_empty() { None } else { Some(detail) },
    })
}

pub struct ServerLogStream {
    forward: Box<dyn FnMut(&ServerLogPayload)>,
    mirror: Option<Box<dyn FnMut(&str)>>,
}

impl ServerLogStream {
    pub fn write(&mut self, chunk: &str) {
        if let Some(mirror) = self.mirror.as_mut() {
            mirror(chunk);
        }
        if let Some(payload) = server_log_payload(chunk) {
            (self.forward)(&payload);
        }
    }
}

pub fn create_server_log_stream(
    mut forward: impl FnMut(&ServerLogPayload) + 'static,
    mirror: Option<Box<dyn FnMut(&str)>>,
) -> ServerLogStream {
    ServerLogStream { forward: Box::new(move |payload| forward(payload)), mirror }
}

pub fn desktop_server_logger_level(packaged: bool) -> &'static str {
    if packaged { "warn" } else { "info" }
}

pub fn desktop_server_logger_mirrors_packaged(packaged: bool) -> bool {
    !packaged
}

pub fn create_desktop_server_logger(
    packaged: bool,
    forward: impl FnMut(&ServerLogPayload) + 'static,
    mirror: Option<Box<dyn FnMut(&str)>>,
) -> (&'static str, ServerLogStream) {
    let level = desktop_server_logger_level(packaged);
    let effective_mirror = if desktop_server_logger_mirrors_packaged(packaged) {
        mirror
    } else {
        None
    };
    (level, create_server_log_stream(forward, effective_mirror))
}

fn mirror_to_stdout(chunk: &str) {
    use std::io::Write;
    let _ = std::io::stdout().write_all(chunk.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn extracts_warn_and_error_payloads() {
        assert_eq!(server_log_payload("not json"), None);
        assert_eq!(server_log_payload("[1]"), None);
        assert_eq!(server_log_payload("null"), None);
        assert_eq!(server_log_payload(r#"{"level":30,"msg":"info"}"#), None);
        assert_eq!(server_log_payload(r#"{"level":"40","msg":"warn"}"#), None);
        let warn = server_log_payload(r#"{"level":40,"time":123,"msg":"hello","name":"srv","extra":{"a":1}}"#).unwrap();
        assert_eq!(warn.level, "warn");
        assert_eq!(warn.message, "hello");
        assert_eq!(warn.detail.unwrap(), json!({"extra":{"a":1}}).as_object().unwrap().clone());
        let error = server_log_payload(r#"{"level":50,"msg":""}"#).unwrap();
        assert_eq!(error.level, "error");
        assert_eq!(error.message, "(no message)");
        assert_eq!(error.detail, None);
        let numeric_msg = server_log_payload(r#"{"level":55,"msg":42}"#).unwrap();
        assert_eq!(numeric_msg.message, "(no message)");
    }

    #[core::prelude::v1::test]
    fn mirrors_chunks_and_forwards_parsed_payloads() {
        let forwarded = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mirrored = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let f = forwarded.clone();
        let m = mirrored.clone();
        let mut stream = create_server_log_stream(
            move |payload| f.borrow_mut().push(payload.clone()),
            Some(Box::new(move |chunk| m.borrow_mut().push(chunk.to_string()))),
        );
        stream.write("plain text\n");
        stream.write(r#"{"level":40,"msg":"first"}"#);
        stream.write(r#"{"level":30,"msg":"ignored"}"#);
        assert_eq!(*mirrored.borrow(), vec![
            "plain text\n".to_string(),
            r#"{"level":40,"msg":"first"}"#.to_string(),
            r#"{"level":30,"msg":"ignored"}"#.to_string(),
        ]);
        assert_eq!(forwarded.borrow().len(), 1);
        assert_eq!(forwarded.borrow()[0].message, "first");
        assert_eq!(desktop_server_logger_level(true), "warn");
        assert_eq!(desktop_server_logger_level(false), "info");
        assert!(!desktop_server_logger_mirrors_packaged(true));
        assert!(desktop_server_logger_mirrors_packaged(false));
    }
}
