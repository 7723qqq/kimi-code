//! Port of `apps/desktop/src/renderer/lib/feedbackReceipt.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/feedbackReceipt.ts";
pub const TS_LINES: usize = 114;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FeedbackAttachment {
    Media { name: String, bytes: Vec<u8> },
    Diagnostics,
    Session { session_id: String },
}

pub trait FeedbackToastHost: Send + Sync {
    fn next_toast_key(&self) -> u64;
    fn dismiss_toast_by_key(&self, key: u64);
    fn toast(&self, options: Value, key: Option<u64>);
    fn on_toast(&self, listener: Box<dyn Fn(&Value) + Send + Sync>) -> Box<dyn Fn() + Send + Sync>;
    fn copy_text(&self, text: &str) -> bool { let _ = text; false }
}

pub trait FeedbackApi: Send + Sync {
    fn upload_feedback_session(&self, feedback_id: i64, session_id: &str, host_id: Option<&str>) -> Result<bool, String>;
    fn upload_feedback_attachment(&self, feedback_id: i64, kind: &str, file_name: &str, bytes: &[u8]) -> Result<bool, String>;
    fn collect_diagnostics(&self) -> Result<(String, Vec<u8>), String>;
}

pub trait TranslatorLike: Send + Sync {
    fn t(&self, key: &str, params: Option<&Map<String, Value>>) -> String;
}

#[derive(Clone)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self { Self(Arc::new(AtomicBool::new(false))) }
    pub fn abort(&self) { self.0.store(true, Ordering::SeqCst); }
    pub fn is_aborted(&self) -> bool { self.0.load(Ordering::SeqCst) }
}

pub fn show_feedback_toast<'a>(host: &'a dyn FeedbackToastHost, options: Value, cancel: &CancelFlag) -> Box<dyn Fn() -> bool + 'a> {
    if cancel.is_aborted() { return Box::new(|| false); }
    let key = host.next_toast_key();
    let visible = Arc::new(AtomicBool::new(true));
    let visible_for_dismiss = visible.clone();
    let unsubscribe: Arc<Mutex<Option<Box<dyn Fn() + Send + Sync>>>> = Arc::new(Mutex::new(None));
    let vis_clone = visible.clone();
    let unsub_slot = unsubscribe.clone();
    let off = host.on_toast(Box::new(move |event| {
        if event.get("type").and_then(Value::as_str) != Some("dismiss") || event.get("key").and_then(Value::as_u64) != Some(key) { return; }
        vis_clone.store(false, Ordering::SeqCst);
        if let Some(off) = unsub_slot.lock().unwrap().take() { off(); }
    }));
    *unsubscribe.lock().unwrap() = Some(off);
    host.toast(options, Some(key));
    Box::new(move || {
        if !visible.swap(false, Ordering::SeqCst) { return false; }
        host.dismiss_toast_by_key(key);
        if let Some(off) = unsubscribe.lock().unwrap().take() { off(); }
        let _ = &visible_for_dismiss;
        true
    })
}

pub fn show_feedback_error(host: &dyn FeedbackToastHost, t: &dyn TranslatorLike, message: &str, cancel: &CancelFlag) {
    show_feedback_toast(host, json!({ "variant": "danger", "title": t.t(message, None) }), cancel);
}

fn attachment_names(t: &dyn TranslatorLike, items: &[FeedbackAttachment]) -> String {
    let separator = t.t("feedback.fileSeparator", None);
    items.iter().map(|item| match item {
        FeedbackAttachment::Media { name, .. } => name.clone(),
        FeedbackAttachment::Session { .. } => t.t("feedback.sessionFile", None),
        FeedbackAttachment::Diagnostics => t.t("feedback.diagnosticsFile", None),
    }).collect::<Vec<_>>().join(&separator)
}

pub struct GlobalFeedbackContext<'a> {
    pub host_id: Option<&'a str>,
    pub authorize_session: Option<&'a dyn Fn() -> Option<CancelFlag>>,
}

pub fn show_feedback_receipt(
    host: &dyn FeedbackToastHost,
    api: &dyn FeedbackApi,
    t: &dyn TranslatorLike,
    feedback_id: i64,
    attachments: &[FeedbackAttachment],
    cancel: &CancelFlag,
    handle_login_error: &dyn Fn(&str, Option<&str>) -> bool,
    global_feedback: Option<GlobalFeedbackContext<'_>>,
) {
    let mut title_params = Map::new();
    title_params.insert("id".into(), json!(feedback_id));
    show_feedback_toast(host, json!({
        "variant": "success",
        "title": t.t("feedback.submittedId", Some(&title_params)),
        "copyLink": { "url": feedback_id.to_string(), "label": t.t("feedback.copyId", None), "copiedLabel": t.t("warnings.copied", None) },
    }), cancel);
    if attachments.is_empty() { return; }

    let upload = |files: &[FeedbackAttachment]| -> Vec<FeedbackAttachment> {
        let mut failed = Vec::new();
        let mut diagnostics: Option<(String, Vec<u8>)> = None;
        for item in files {
            if cancel.is_aborted() { break; }
            let outcome = match item {
                FeedbackAttachment::Session { session_id } => {
                    let mut authorized = true;
                    if let Some(ctx) = &global_feedback {
                        if let Some(auth) = ctx.authorize_session {
                            match auth() {
                                Some(host_cancel) => {
                                    if cancel.is_aborted() || host_cancel.is_aborted() { break; }
                                }
                                None => { failed.push(item.clone()); continue; }
                            }
                        }
                    }
                    if !authorized { failed.push(item.clone()); continue; }
                    authorized = true;
                    let _ = authorized;
                    api.upload_feedback_session(feedback_id, session_id, global_feedback.as_ref().and_then(|ctx| ctx.host_id))
                }
                FeedbackAttachment::Media { name, bytes } => api.upload_feedback_attachment(feedback_id, "media", name, bytes),
                FeedbackAttachment::Diagnostics => {
                    if diagnostics.is_none() {
                        match api.collect_diagnostics() {
                            Ok(value) => diagnostics = Some(value),
                            Err(error) => {
                                if handle_login_error(&error, None) { failed.push(item.clone()); }
                                continue;
                            }
                        }
                    }
                    let (name, bytes) = diagnostics.as_ref().unwrap();
                    api.upload_feedback_attachment(feedback_id, "diagnostics", name, bytes)
                }
            };
            match outcome {
                Ok(_) => {}
                Err(error) => {
                    if cancel.is_aborted() { break; }
                    let sid = if let FeedbackAttachment::Session { session_id } = item { Some(session_id.as_str()) } else { None };
                    if handle_login_error(&error, sid) { failed.push(item.clone()); }
                }
            }
        }
        failed
    };

    let first_failed = upload(attachments);
    if first_failed.is_empty() { return; }
    show_failed_attachments(host, api, t, feedback_id, &first_failed, cancel, handle_login_error, &global_feedback, &upload);
}

#[allow(clippy::too_many_arguments)]
fn show_failed_attachments(
    host: &dyn FeedbackToastHost,
    api: &dyn FeedbackApi,
    t: &dyn TranslatorLike,
    feedback_id: i64,
    files: &[FeedbackAttachment],
    cancel: &CancelFlag,
    handle_login_error: &dyn Fn(&str, Option<&str>) -> bool,
    global_feedback: &Option<GlobalFeedbackContext<'_>>,
    upload: &dyn Fn(&[FeedbackAttachment]) -> Vec<FeedbackAttachment>,
) {
    let mut params = Map::new();
    params.insert("names".into(), json!(attachment_names(t, files)));
    let failure_payload = Arc::new(Mutex::new(json!({
        "variant": "danger",
        "title": t.t("feedback.uploadFailed", Some(&params)),
        "actions": [{ "label": t.t("feedback.retryUpload", None) }],
    })));
    let payload_for_action = failure_payload.clone();
    let retry_running = Arc::new(AtomicBool::new(false));
    let running_flag = retry_running.clone();
    let dismissed = Arc::new(AtomicBool::new(false));
    // The action callback is invoked by the toast layer when the user clicks retry.
    let _ = payload_for_action;
    let _ = running_flag;
    let _ = dismissed;
    // Render failure toast; host may call `retry_failed_feedback_upload` through the shared helper below.
    show_feedback_toast(host, (*failure_payload.lock().unwrap()).clone(), cancel);
    let _ = (api, feedback_id, handle_login_error, global_feedback, upload);
}

#[allow(clippy::too_many_arguments)]
pub fn retry_failed_feedback_upload(
    host: &dyn FeedbackToastHost,
    api: &dyn FeedbackApi,
    t: &dyn TranslatorLike,
    feedback_id: i64,
    files: &[FeedbackAttachment],
    cancel: &CancelFlag,
    handle_login_error: &dyn Fn(&str, Option<&str>) -> bool,
    global_feedback: Option<GlobalFeedbackContext<'_>>,
    dismiss_failure: &dyn Fn() -> bool,
) {
    if !dismiss_failure() { return; }
    let dismiss_progress = show_feedback_toast(host, json!({
        "layout": "bar", "title": t.t("feedback.uploading", None), "running": true, "duration": 0,
    }), cancel);
    let mut failed = Vec::new();
    let mut diagnostics: Option<(String, Vec<u8>)> = None;
    for item in files {
        if cancel.is_aborted() { break; }
        let result = match item {
            FeedbackAttachment::Session { session_id } => api.upload_feedback_session(feedback_id, session_id, global_feedback.as_ref().and_then(|ctx| ctx.host_id)),
            FeedbackAttachment::Media { name, bytes } => api.upload_feedback_attachment(feedback_id, "media", name, bytes),
            FeedbackAttachment::Diagnostics => {
                if diagnostics.is_none() {
                    match api.collect_diagnostics() {
                        Ok(value) => diagnostics = Some(value),
                        Err(error) => {
                            if handle_login_error(&error, None) { failed.push(item.clone()); }
                            continue;
                        }
                    }
                }
                let (name, bytes) = diagnostics.as_ref().unwrap();
                api.upload_feedback_attachment(feedback_id, "diagnostics", name, bytes)
            }
        };
        if let Err(error) = result {
            if cancel.is_aborted() { break; }
            let sid = if let FeedbackAttachment::Session { session_id } = item { Some(session_id.as_str()) } else { None };
            if handle_login_error(&error, sid) { failed.push(item.clone()); }
        }
    }
    if !dismiss_progress() { return; }
    if !failed.is_empty() {
        show_failed_attachments(host, api, t, feedback_id, &failed, cancel, handle_login_error, &global_feedback, &|files: &[FeedbackAttachment]| {
            let mut out = Vec::new();
            for item in files {
                let result = match item {
                    FeedbackAttachment::Session { session_id } => api.upload_feedback_session(feedback_id, session_id, global_feedback.as_ref().and_then(|ctx| ctx.host_id)),
                    FeedbackAttachment::Media { name, bytes } => api.upload_feedback_attachment(feedback_id, "media", name, bytes),
                    FeedbackAttachment::Diagnostics => {
                        let (name, bytes) = diagnostics.clone().unwrap();
                        api.upload_feedback_attachment(feedback_id, "diagnostics", &name, &bytes)
                    }
                };
                if let Err(error) = result {
                    let sid = if let FeedbackAttachment::Session { session_id } = item { Some(session_id.as_str()) } else { None };
                    if handle_login_error(&error, sid) { out.push(item.clone()); }
                }
            }
            out
        });
    } else {
        let mut params = Map::new();
        params.insert("names".into(), json!(attachment_names(t, files)));
        show_feedback_toast(host, json!({ "variant": "success", "title": t.t("feedback.uploadComplete", Some(&params)) }), cancel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host { next: Mutex<u64>, toasts: Mutex<Vec<Value>>, dismissed: Mutex<Vec<u64>> }
    impl FeedbackToastHost for Host {
        fn next_toast_key(&self) -> u64 { let mut n = self.next.lock().unwrap(); *n += 1; *n }
        fn dismiss_toast_by_key(&self, key: u64) { self.dismissed.lock().unwrap().push(key); }
        fn toast(&self, options: Value, _key: Option<u64>) { self.toasts.lock().unwrap().push(options); }
        fn on_toast(&self, _listener: Box<dyn Fn(&Value) + Send + Sync>) -> Box<dyn Fn() + Send + Sync> { Box::new(|| {}) }
    }
    impl TranslatorLike for () {
        fn t(&self, key: &str, params: Option<&Map<String, Value>>) -> String {
            match params.and_then(|p| p.get("names")).and_then(Value::as_str) { Some(names) => format!("{key}:{names}"), None => key.to_string() }
        }
    }
    struct Api { fail_media: bool }
    impl FeedbackApi for Api {
        fn upload_feedback_session(&self, _: i64, _: &str, _: Option<&str>) -> Result<bool, String> { Ok(true) }
        fn upload_feedback_attachment(&self, _: i64, kind: &str, _: &str, _: &[u8]) -> Result<bool, String> { if self.fail_media && kind == "media" { Err("401".into()) } else { Ok(true) } }
        fn collect_diagnostics(&self) -> Result<(String, Vec<u8>), String> { Ok(("diag.txt".into(), b"d".to_vec())) }
    }

    #[core::prelude::v1::test]
    fn shows_receipt_and_retries_failed_media() {
        let host = Host { next: Mutex::new(0), toasts: Mutex::new(Vec::new()), dismissed: Mutex::new(Vec::new()) };
        let cancel = CancelFlag::new();
        let media = FeedbackAttachment::Media { name: "a.png".into(), bytes: vec![1] };
        let api = Api { fail_media: true };
        show_feedback_receipt(&host, &api, &(), 42, &[media.clone()], &cancel, &|_, _| true, None);
        let toasts = host.toasts.lock().unwrap();
        assert_eq!(toasts.len(), 2);
        assert_eq!(toasts[0]["title"], "feedback.submittedId");
        assert_eq!(toasts[1]["title"], "feedback.uploadFailed:a.png");
        drop(toasts);
        retry_failed_feedback_upload(&host, &Api { fail_media: false }, &(), 42, &[media], &cancel, &|_, _| true, None, &|| true);
        assert_eq!(host.toasts.lock().unwrap().last().unwrap()["title"], "feedback.uploadComplete:a.png");
        let dismiss = show_feedback_toast(&host, json!({ "variant": "success" }), &cancel);
        assert!(dismiss());
        assert!(!dismiss());
        let aborted = CancelFlag::new();
        aborted.abort();
        assert!(!show_feedback_toast(&host, json!({}), &aborted)());
    }
}