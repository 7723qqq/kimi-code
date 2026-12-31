//! Port of `apps/desktop/src/renderer/lib/feedbackTelemetry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};
use std::collections::HashSet;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/feedbackTelemetry.ts";
pub const TS_LINES: usize = 78;
pub const KIMI_AUTH_REQUIRED_CODE: i64 = 40111;
pub const KIMI_AUTH_REJECTED_CODE: i64 = 40112;
pub const FILE_TOO_LARGE: i64 = 41301;
pub const SESSION_NOT_FOUND: i64 = 40401;
pub const FEEDBACK_REJECTED: i64 = 40936;
pub const VALIDATION_FAILED: i64 = 40001;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FeedbackClientFailure {
    pub error_class: String,
    pub error_code: Option<String>,
    pub http_status: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackErrorInput {
    pub signal_aborted: bool,
    pub error_name: Option<String>,
    pub is_error_object: bool,
    pub api_error_code: Option<i64>,
    pub is_api_error: bool,
    pub is_network_error: bool,
    pub is_timeout_error: bool,
    pub network_status: Option<u16>,
}

pub fn feedback_api_error_class(code: Option<i64>) -> &'static str {
    match code {
        Some(KIMI_AUTH_REQUIRED_CODE) => "auth_required",
        Some(KIMI_AUTH_REJECTED_CODE) => "access_denied",
        Some(FILE_TOO_LARGE) => "file_too_large",
        Some(SESSION_NOT_FOUND) => "session_not_found",
        Some(FEEDBACK_REJECTED) => "feedback_rejected",
        Some(VALIDATION_FAILED) => "validation_failed",
        _ => "api",
    }
}

pub fn classify_feedback_client_error(input: &FeedbackErrorInput) -> FeedbackClientFailure {
    if input.signal_aborted || (input.is_error_object && input.error_name.as_deref() == Some("AbortError")) {
        return FeedbackClientFailure { error_class: "aborted".into(), ..Default::default() };
    }
    if input.is_api_error {
        return FeedbackClientFailure {
            error_class: feedback_api_error_class(input.api_error_code).into(),
            error_code: input.api_error_code.map(|c| c.to_string()),
            http_status: None,
        };
    }
    if input.is_network_error {
        return FeedbackClientFailure {
            error_class: if input.is_timeout_error { "timeout" } else { "network" }.into(),
            error_code: None,
            http_status: input.network_status,
        };
    }
    FeedbackClientFailure { error_class: "unknown".into(), ..Default::default() }
}

pub fn classify_feedback_transport_error(error: &str, signal_aborted: bool) -> FeedbackClientFailure {
    let api_error_code = error.strip_prefix("api code ").and_then(|error| error.split_once(':')).and_then(|(code, _)| code.parse().ok());
    let network_status = error.strip_prefix("HTTP ").and_then(|error| error.split_once(':')).and_then(|(status, _)| status.parse().ok());
    let lower = error.to_ascii_lowercase();
    let is_timeout_error = lower.contains("timed out") || lower.contains("timeout");
    classify_feedback_client_error(&FeedbackErrorInput {
        signal_aborted,
        api_error_code,
        is_api_error: api_error_code.is_some(),
        is_network_error: network_status.is_some() || is_timeout_error || lower.contains("connection") || lower.contains("socket"),
        is_timeout_error,
        network_status,
        ..Default::default()
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedMediaFile {
    pub mime_type: String,
    pub size_bytes: u64,
}

pub fn feedback_media_validation_class(key: &str) -> &'static str {
    match key {
        "feedback.mediaType" => "invalid_type",
        "feedback.emptyMedia" => "empty_file",
        "feedback.mediaCount" => "too_many_files",
        "feedback.videoCount" => "too_many_videos",
        "feedback.imageSize" | "feedback.videoSize" => "file_too_large",
        _ => "validation_failed",
    }
}

pub fn track_feedback_media_validation(
    errors: &[String],
    files: &[SelectedMediaFile],
    session_id: Option<&str>,
    track: &mut impl FnMut(&str, &Value),
) {
    if errors.is_empty() {
        return;
    }
    let total_bytes: u64 = files.iter().map(|f| f.size_bytes).sum();
    let media_kind = if !files.is_empty() && files.iter().all(|f| f.mime_type.starts_with("image/")) {
        Some("image")
    } else if !files.is_empty() && files.iter().all(|f| f.mime_type.starts_with("video/")) {
        Some("video")
    } else {
        None
    };
    let mut seen = HashSet::new();
    for key in errors {
        if !seen.insert(key.as_str()) {
            continue;
        }
        let mut props = Map::new();
        props.insert("emitter".into(), json!("client"));
        props.insert("attachment_kind".into(), json!("media"));
        props.insert("stage".into(), json!("validation"));
        props.insert("outcome".into(), json!("validation_rejected"));
        props.insert("duration_ms".into(), json!(0));
        props.insert("attempt".into(), json!("initial"));
        if let Some(session_id) = session_id {
            props.insert("session_id".into(), json!(session_id));
        }
        if let Some(media_kind) = media_kind {
            props.insert("media_kind".into(), json!(media_kind));
        }
        props.insert("size_bytes".into(), json!(total_bytes));
        props.insert("error_class".into(), json!(feedback_media_validation_class(key)));
        track("feedback_attachment_upload", &Value::Object(props));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classifies_native_transport_errors() {
        let auth = classify_feedback_transport_error("api code 40111: sign in required", false);
        assert_eq!((auth.error_class.as_str(), auth.error_code.as_deref()), ("auth_required", Some("40111")));
        let network = classify_feedback_transport_error("HTTP 503: unavailable", false);
        assert_eq!((network.error_class.as_str(), network.http_status), ("network", Some(503)));
        assert_eq!(classify_feedback_transport_error("connection timed out", false).error_class, "timeout");
        assert_eq!(classify_feedback_transport_error("api code 40111: sign in required", true).error_class, "aborted");
        assert_eq!(classify_feedback_transport_error("malformed response", false).error_class, "unknown");
    }

    #[core::prelude::v1::test]
    fn classifies_errors_and_tracks_media_validation() {
        assert_eq!(classify_feedback_client_error(&FeedbackErrorInput { signal_aborted: true, ..Default::default() }).error_class, "aborted");
        assert_eq!(classify_feedback_client_error(&FeedbackErrorInput { is_error_object: true, error_name: Some("AbortError".into()), ..Default::default() }).error_class, "aborted");
        let api = classify_feedback_client_error(&FeedbackErrorInput { is_api_error: true, api_error_code: Some(KIMI_AUTH_REQUIRED_CODE), ..Default::default() });
        assert_eq!(api.error_class, "auth_required");
        assert_eq!(api.error_code.as_deref(), Some("40111"));
        let api_none = classify_feedback_client_error(&FeedbackErrorInput { is_api_error: true, ..Default::default() });
        assert_eq!(api_none.error_class, "api");
        assert_eq!(api_none.error_code, None);
        let net = classify_feedback_client_error(&FeedbackErrorInput { is_network_error: true, is_timeout_error: true, network_status: Some(504), ..Default::default() });
        assert_eq!((net.error_class.as_str(), net.http_status), ("timeout", Some(504)));
        assert_eq!(classify_feedback_client_error(&FeedbackErrorInput::default()).error_class, "unknown");
        let mut events = Vec::new();
        let files = vec![SelectedMediaFile { mime_type: "image/png".into(), size_bytes: 10 }, SelectedMediaFile { mime_type: "image/jpeg".into(), size_bytes: 5 }];
        {
        let mut track = |name: &str, props: &Value| events.push((name.to_string(), props.clone()));
        track_feedback_media_validation(&["feedback.mediaCount".into(), "feedback.mediaCount".into(), "feedback.mediaSize".into()], &files, Some("s1"), &mut track);
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].1["error_class"], "too_many_files");
        assert_eq!(events[1].1["error_class"], "validation_failed");
        assert_eq!(events[0].1["media_kind"], "image");
        assert_eq!(events[0].1["size_bytes"], 15);
        assert_eq!(events[0].1["session_id"], "s1");
        events.clear();
        { let mut track = |name: &str, props: &Value| events.push((name.to_string(), props.clone()));
        track_feedback_media_validation(&[], &files, None, &mut track); }
        assert!(events.is_empty());
    }
}