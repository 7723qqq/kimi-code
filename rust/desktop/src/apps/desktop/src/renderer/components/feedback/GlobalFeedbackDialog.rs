//! Port of `apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue` (401 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::components::feedback::feedbackMedia::{
    add_feedback_media, FeedbackFileInput, FeedbackMedia, FEEDBACK_MEDIA_LIMIT,
};
use crate::apps::desktop::src::renderer::composables::useDesktopFeedback::{
    parse_feedback_contact, FEEDBACK_DESCRIPTION_LIMIT,
};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/GlobalFeedbackDialog.vue";
pub const TS_LINES: usize = 401;

pub const TS_FUNCTIONS: &[&str] = &[
    "blankDraft",
    "dialogHostKind",
    "resetMediaErrors",
    "clearDraft",
    "focusContact",
    "clearContact",
    "validateContact",
    "trackClosed",
    "addMedia",
    "removeMedia",
    "pasteMedia",
    "dragFile",
    "close",
    "submit",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("Submission", "type"),
];

pub const FEEDBACK_CATEGORIES: &[&str] = &["bug", "suggestion", "other"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FeedbackDraft {
    pub sessionId: String,
    pub uploadSessionId: String,
    pub category: Value,
    pub description: String,
    pub contact: String,
    pub initialContact: String,
    pub media: Vec<Value>,
    pub includeDiagnostics: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Submission {
    Editing,
    Submitting,
    Failed { message_key: String },
}

impl Default for Submission {
    fn default() -> Self {
        Self::Editing
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub target: Value,
    pub supportsSessionUpload: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalFeedbackDialogState {
    pub category: String,
    pub session_id: Option<String>,
    pub upload_session_id: Option<String>,
    pub description: String,
    pub contact: String,
    pub initial_contact: String,
    pub media: Vec<FeedbackMedia>,
    pub include_diagnostics: bool,
    pub contact_invalid: bool,
    pub submission: Submission,
    pub drag_depth: usize,
    pub media_errors: Vec<String>,
    pub close_tracked: bool,
    pub submitted_feedback_id: Option<i64>,
}

impl GlobalFeedbackDialogState {
    pub fn blank(session_id: Option<String>, saved_contact: &str) -> Self {
        Self {
            category: "bug".to_string(),
            session_id,
            upload_session_id: None,
            description: String::new(),
            contact: saved_contact.to_string(),
            initial_contact: saved_contact.to_string(),
            media: Vec::new(),
            include_diagnostics: false,
            contact_invalid: false,
            submission: Submission::Editing,
            drag_depth: 0,
            media_errors: Vec::new(),
            close_tracked: true,
            submitted_feedback_id: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.submission, Submission::Submitting)
    }

    pub fn over_limit(&self) -> bool {
        self.description.encode_utf16().count() as i64 > FEEDBACK_DESCRIPTION_LIMIT
    }

    pub fn has_draft(&self) -> bool {
        self.category != "bug"
            || !self.description.is_empty()
            || self.contact != self.initial_contact
            || !self.media.is_empty()
            || self.include_diagnostics
            || self.upload_session_id.is_some()
    }

    pub fn available_session_id<'a>(
        supports_session_upload: bool,
        target_session_id: Option<&'a str>,
    ) -> Option<&'a str> {
        if supports_session_upload {
            target_session_id
        } else {
            None
        }
    }

    pub fn can_submit(&self) -> bool {
        !self.is_busy() && !self.description.trim().is_empty() && !self.over_limit()
    }

    pub fn submit_button_label_key(&self) -> &'static str {
        if matches!(self.submission, Submission::Failed { .. }) {
            "feedback.resubmit"
        } else {
            "feedback.submitGlobal"
        }
    }

    pub fn set_contact(&mut self, value: String) {
        self.contact = value;
        if self.contact_invalid && parse_feedback_contact(&self.contact).ok {
            self.contact_invalid = false;
        }
    }

    pub fn validate_contact(&mut self) -> bool {
        let valid = parse_feedback_contact(&self.contact).ok;
        self.contact_invalid = !valid;
        valid
    }

    pub fn clear_contact(&mut self) {
        if self.is_busy() {
            return;
        }
        self.contact.clear();
        self.contact_invalid = false;
    }

    pub fn reset_media_errors(&mut self) {
        self.media_errors.clear();
    }

    pub fn add_media(
        &mut self,
        files: &[FeedbackFileInput],
        create_object_url: &impl Fn(&FeedbackFileInput) -> String,
    ) -> Vec<String> {
        if self.is_busy() {
            return Vec::new();
        }
        self.reset_media_errors();
        let errors = add_feedback_media(&mut self.media, files, create_object_url);
        self.media_errors = errors.clone();
        errors
    }

    pub fn remove_media(&mut self, url: &str) -> bool {
        if self.is_busy() {
            return false;
        }
        let before = self.media.len();
        self.media.retain(|item| item.url != url);
        self.reset_media_errors();
        self.media.len() != before
    }

    pub fn handle_drag_event(
        &mut self,
        event_type: &str,
        has_files: bool,
        files: &[FeedbackFileInput],
        create_object_url: &impl Fn(&FeedbackFileInput) -> String,
    ) -> Option<&'static str> {
        if !has_files {
            return None;
        }
        if self.is_busy() {
            return Some("none");
        }
        match event_type {
            "drop" => {
                self.drag_depth = 0;
                let _ = self.add_media(files, create_object_url);
                None
            }
            "dragleave" => {
                self.drag_depth = self.drag_depth.saturating_sub(1);
                None
            }
            "dragenter" => {
                self.drag_depth += 1;
                None
            }
            _ => {
                self.drag_depth = self.drag_depth.max(1);
                Some("copy")
            }
        }
    }

    pub fn is_drag_full(&self) -> bool {
        self.media.len() >= FEEDBACK_MEDIA_LIMIT
    }

    pub fn close(&mut self, saved_contact: &str) -> Vec<String> {
        self.clear_draft(saved_contact)
    }

    pub fn submit(&mut self, feedback_id: i64) {
        self.submitted_feedback_id = Some(feedback_id);
    }

    pub fn clear_draft(&mut self, saved_contact: &str) -> Vec<String> {
        let revoked: Vec<String> = self.media.iter().map(|m| m.url.clone()).collect();
        *self = Self::blank(None, saved_contact);
        revoked
    }

    pub fn closed_telemetry_payload(
        &mut self,
        source: &str,
        target_session_id: Option<&str>,
        supports_session_upload: bool,
        host_kind: &str,
    ) -> Option<Value> {
        if self.close_tracked {
            return None;
        }
        self.close_tracked = true;
        let available = Self::available_session_id(supports_session_upload, target_session_id);
        let outcome = if self.submitted_feedback_id.is_some() {
            "submitted"
        } else {
            "abandoned"
        };
        let mut obj = serde_json::Map::new();
        obj.insert("action".into(), json!("closed"));
        obj.insert("source".into(), json!(source));
        obj.insert("outcome".into(), json!(outcome));
        obj.insert("category".into(), json!(self.category));
        obj.insert("has_text".into(), json!(!self.description.trim().is_empty()));
        obj.insert("over_limit".into(), json!(self.over_limit()));
        obj.insert("media_count".into(), json!(self.media.len()));
        obj.insert(
            "upload_session".into(),
            json!(
                self.upload_session_id.is_some()
                    && self.upload_session_id.as_deref() == available
            ),
        );
        obj.insert("upload_logs".into(), json!(self.include_diagnostics));
        if let Some(id) = self.submitted_feedback_id {
            obj.insert("feedback_id".into(), json!(id));
        }
        if let Some(sid) = target_session_id {
            obj.insert("session_id".into(), json!(sid));
        }
        obj.insert("host_kind".into(), json!(host_kind));
        Some(Value::Object(obj))
    }
}

pub fn dialog_host_kind(host_kind_lookup: Option<&str>, session_id: Option<&str>) -> &'static str {
    match host_kind_lookup {
        Some("local") => "local",
        Some("ssh") => "ssh",
        Some("none") => "none",
        _ => {
            if session_id.is_none() {
                "none"
            } else {
                "local"
            }
        }
    }
}

pub fn global_feedback_dialog_el(state: &GlobalFeedbackDialogState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let can_submit = state.can_submit();
    div()
        .w(px(480.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(if state.drag_depth > 0 { th.accent } else { th.line })
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .flex()
                .gap(px(6.0))
                .children(FEEDBACK_CATEGORIES.iter().map(|cat| {
                    let active = state.category == *cat;
                    div()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(if active { th.send_bg } else { th.surface })
                        .text_xs()
                        .text_color(if active { th.send_icon } else { th.text_strong })
                        .child(*cat)
                })),
        )
        .child(
            div()
                .min_h(px(88.0))
                .p(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(if state.over_limit() { th.danger } else { th.line })
                .bg(th.sidebar_bg)
                .text_xs()
                .text_color(th.text)
                .child(state.description.clone()),
        )
        .when(!state.media.is_empty(), |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(th.muted)
                    .child(format!("{} / {}", state.media.len(), FEEDBACK_MEDIA_LIMIT)),
            )
        })
        .when(state.contact_invalid, |el| {
            el.child(div().text_xs().text_color(th.danger).child("Invalid contact"))
        })
        .child(
            div()
                .flex()
                .justify_end()
                .child(
                    div()
                        .px(px(12.0))
                        .py(px(6.0))
                        .rounded(px(8.0))
                        .bg(if can_submit { th.send_bg } else { th.surface })
                        .text_xs()
                        .text_color(if can_submit { th.send_icon } else { th.faint })
                        .child(state.submit_button_label_key()),
                ),
        )
        .into_any_element()
}

impl GlobalFeedbackDialogState {
    pub fn blank_draft(session_id: Option<String>, saved_contact: &str) -> Self {
        Self::blank(session_id, saved_contact)
    }

    pub fn focus_contact(&mut self) -> bool {
        self.contact_invalid = false;
        true
    }

    pub fn track_closed(&mut self) -> bool {
        if self.close_tracked {
            return false;
        }
        self.close_tracked = true;
        true
    }

    pub fn paste_media(
        &mut self,
        files: &[FeedbackFileInput],
        create_object_url: &impl Fn(&FeedbackFileInput) -> String,
    ) -> usize {
        let before = self.media.len();
        let errors = add_feedback_media(&mut self.media, files, create_object_url);
        self.media_errors.extend(errors);
        self.media.len().saturating_sub(before)
    }

    pub fn drag_file(&mut self, entering: bool) -> usize {
        if entering {
            self.drag_depth = self.drag_depth.saturating_add(1);
        } else {
            self.drag_depth = self.drag_depth.saturating_sub(1);
        }
        self.drag_depth
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_draft_validation_media_drag_and_close_telemetry() {
        let mut state = GlobalFeedbackDialogState::blank(Some("s1".into()), "a@b.com");
        assert!(!state.has_draft());
        assert!(!state.can_submit());
        state.description = "something broke".into();
        assert!(state.has_draft());
        assert!(state.can_submit());

        state.set_contact("invalid".into());
        assert!(!state.validate_contact());
        assert!(state.contact_invalid);
        state.set_contact("user@example.com".into());
        assert!(!state.contact_invalid);

        let url = |f: &FeedbackFileInput| format!("blob:{}", f.name);
        let file = FeedbackFileInput {
            mime_type: "image/png".into(),
            size: 100,
            name: "shot.png".into(),
        };
        assert_eq!(state.handle_drag_event("dragenter", true, &[], &url), None);
        assert_eq!(state.drag_depth, 1);
        assert_eq!(state.handle_drag_event("dragover", true, &[], &url), Some("copy"));
        assert_eq!(state.handle_drag_event("drop", true, &[file], &url), None);
        assert_eq!(state.drag_depth, 0);
        assert_eq!(state.media.len(), 1);
        assert!(state.remove_media("blob:shot.png"));
        assert!(state.media.is_empty());

        state.description = "x".repeat(FEEDBACK_DESCRIPTION_LIMIT as usize + 1);
        assert!(state.over_limit());
        assert!(!state.can_submit());

        state.close_tracked = false;
        state.submitted_feedback_id = Some(99);
        state.upload_session_id = Some("s1".into());
        let event = state
            .closed_telemetry_payload("menu", Some("s1"), true, dialog_host_kind(None, Some("s1")))
            .unwrap();
        assert_eq!(event["outcome"], "submitted");
        assert_eq!(event["feedback_id"], 99);
        assert_eq!(event["upload_session"], true);
        assert_eq!(event["host_kind"], "local");
        assert!(state.closed_telemetry_payload("menu", Some("s1"), true, "local").is_none());

        state.submission = Submission::Failed { message_key: "feedback.globalSubmitFailed".into() };
        assert_eq!(state.submit_button_label_key(), "feedback.resubmit");
    }
}

use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{CancelFlag, FeedbackAttachment};
use crate::packages::app_core::src::api::daemon::http::Http;
use std::cell::RefCell;
use std::sync::Arc;

#[derive(Clone)]
struct NativeFeedbackTarget { owner: EntityId, session_id: Option<String>, source: String, generation: u64 }
thread_local! {
    static NATIVE_FEEDBACK_TARGET: RefCell<Option<NativeFeedbackTarget>> = const { RefCell::new(None) };
    static NATIVE_FEEDBACK_GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

struct NativeFeedbackMedia {
    name: String,
    mime: String,
    bytes: Vec<u8>,
    preview: Option<Arc<gpui_kit::Image>>,
}

fn native_feedback_file(path: &std::path::Path, cancel: &CancelFlag) -> Result<NativeFeedbackMedia, String> {
    use std::io::Read;
    cancel.cancellation().check()?;
    let mime = super::feedbackMedia::native_feedback_mime(&path.to_string_lossy());
    let limit = if mime.starts_with("image/") { 10 * 1024 * 1024 } else if mime.starts_with("video/") { 100 * 1024 * 1024 } else { return Err("feedback.mediaType".to_string()); };
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    if !metadata.is_file() { return Err("feedback.mediaType".to_string()); }
    let size = metadata.len();
    if size == 0 { return Err("feedback.emptyMedia".to_string()); }
    if size > limit { return Err(if mime.starts_with("image/") { "feedback.imageSize" } else { "feedback.videoSize" }.to_string()); }
    let name = path.file_name().ok_or("Feedback attachment has no file name")?.to_string_lossy().to_string();
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(size + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 != size { return Err("Feedback attachment changed while reading".to_string()); }
    cancel.cancellation().check()?;
    let preview = gpui_kit::ImageFormat::from_mime_type(mime).map(|format| Arc::new(gpui_kit::Image::from_bytes(format, bytes.clone())));
    Ok(NativeFeedbackMedia { name, mime: mime.to_string(), bytes, preview })
}

struct NativeGlobalFeedbackView {
    owner: WeakEntity<Desktop>,
    target: NativeFeedbackTarget,
    locale: Locale,
    http: Option<Http>,
    account_id: Option<String>,
    account_loading: bool,
    login_generation: u64,
    draft: GlobalFeedbackDialogState,
    description: Entity<TextareaState>,
    contact: Entity<TextareaState>,
    subscriptions: Vec<Subscription>,
    media: Vec<NativeFeedbackMedia>,
    previewing_media: Option<usize>,
    video_preview: Option<Entity<WebView>>,
    cancel: CancelFlag,
    task: Option<Task<()>>,
    media_task: Option<Task<()>>,
    media_loading: bool,
    error: Option<String>,
    closed: bool,
}

impl Drop for NativeGlobalFeedbackView {
    fn drop(&mut self) {
        self.cancel.abort();
        self.track_close();
        NATIVE_FEEDBACK_TARGET.with_borrow_mut(|slot| { if slot.as_ref().is_some_and(|target| target.generation == self.target.generation) { slot.take(); } });
    }
}

impl NativeGlobalFeedbackView {
    fn new(owner: WeakEntity<Desktop>, target: NativeFeedbackTarget, locale: Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let description = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 8).placeholder(t(locale, "feedback.placeholders.bug")));
        let contact = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 1).placeholder(t(locale, "feedback.contactPlaceholder")));
        let subscriptions = vec![
            cx.subscribe(&description, |this: &mut Self, input, event, cx| {
                if matches!(event, InputEvent::Change) { this.draft.description = input.read(cx).value().to_string(); this.error = None; cx.notify(); }
            }),
            cx.subscribe(&contact, |this: &mut Self, input, event, cx| {
                if matches!(event, InputEvent::Change) { this.draft.set_contact(input.read(cx).value().to_string()); cx.notify(); }
            }),
        ];
        let mut draft = GlobalFeedbackDialogState::blank(target.session_id.clone(), "");
        draft.close_tracked = false;
        let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().ok();
        let cancel = CancelFlag::new();
        let login_generation = http.as_ref().map(|http| super::FeedbackLogin::completed_generation(http, None)).unwrap_or(0);
        let mut view = Self { owner, target, locale, http, account_id: None, account_loading: true, login_generation, draft, description, contact,
            subscriptions, media: Vec::new(), previewing_media: None, video_preview: None, cancel, task: None, media_task: None, media_loading: false, error: None, closed: false };
        view.load_account(window, cx);
        view
    }

    fn load_account(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(http) = self.http.clone() else { self.account_loading = false; self.error = Some(t(self.locale, "feedback.globalSubmitFailed").to_string()); return; };
        let cancel = self.cancel.clone();
        let work = cx.background_executor().spawn(async move { crate::apps::desktop::src::renderer::lib::feedbackReceipt::native_feedback_account_id(&http, None, &cancel) });
        let window = window.window_handle();
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = window.update(cx, |_, window, cx| { let _ = weak.update(cx, |this, cx| {
                this.account_loading = false;
                match result {
                    Ok(account_id) => {
                        let mut host = crate::apps::desktop::src::renderer::composables::useDesktopFeedback::DesktopFeedbackHost::default();
                        let saved = crate::apps::desktop::src::renderer::composables::useDesktopFeedback::load_saved_contact(&mut host, Some(&account_id));
                        if this.draft.contact.is_empty() { this.contact.update(cx, |input, cx| input.set_value(saved.clone(), window, cx)); this.draft.contact = saved.clone(); }
                        this.draft.initial_contact = saved;
                        this.account_id = Some(account_id);
                    }
                    Err(error) => { this.error = Some(error); }
                }
                cx.notify();
            }); });
        }));
    }

    fn track_close(&mut self) {
        if self.closed { return; }
        self.closed = true;
        self.draft.media = self.media.iter().map(|item| FeedbackMedia { name: item.name.clone(), kind: if item.mime.starts_with("video/") { "video" } else { "image" }.into(), url: item.name.clone() }).collect();
        let host_kind = if self.target.session_id.as_deref().and_then(|session| self.http.as_ref().and_then(|http| http.host_router.ownerOf(session))).is_some() { "ssh" } else if self.target.session_id.is_some() { "local" } else { "none" };
        if let Some(payload) = self.draft.closed_telemetry_payload(&self.target.source, self.target.session_id.as_deref(), true, host_kind) {
            crate::diagnostics::track::track_desktop_event("global_feedback_dialog", payload);
        }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.draft.is_busy() { return; }
        self.track_close();
        NATIVE_FEEDBACK_TARGET.with_borrow_mut(|slot| { if slot.as_ref().is_some_and(|target| target.generation == self.target.generation) { slot.take(); } });
        let _ = self.owner.update(cx, |_, cx| cx.notify());
    }

    fn add_media_items(&mut self, items: Vec<Result<NativeFeedbackMedia, String>>, cx: &mut Context<Self>) {
        self.draft.media_errors.clear();
        for item in items {
            let item = match item { Ok(item) => item, Err(error) => { self.draft.media_errors.push(error); continue; } };
            let error = if self.media.len() >= FEEDBACK_MEDIA_LIMIT { Some("feedback.mediaCount") }
                else if item.mime.starts_with("video/") && self.media.iter().any(|item| item.mime.starts_with("video/")) { Some("feedback.videoCount") }
                else if item.bytes.is_empty() { Some("feedback.emptyMedia") }
                else if item.bytes.len() > (if item.mime.starts_with("image/") { 10 } else { 100 }) * 1024 * 1024 { Some(if item.mime.starts_with("image/") { "feedback.imageSize" } else { "feedback.videoSize" }) }
                else { None };
            if let Some(error) = error { if !self.draft.media_errors.iter().any(|value| value == error) { self.draft.media_errors.push(error.into()); } }
            else { self.media.push(item); }
        }
        cx.notify();
    }

    fn preview_media(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.is_busy() { return; }
        if self.previewing_media == Some(index) { self.previewing_media = None; self.video_preview = None; cx.notify(); return; }
        let Some(item) = self.media.get(index) else { return; };
        let video = if item.mime.starts_with("video/") {
            match super::FeedbackVideoPreview::build_feedback_video_preview(&item.mime, &item.bytes, window, cx) {
                Ok(view) => Some(cx.new(|_| view)),
                Err(error) => { self.error = Some(error); cx.notify(); return; }
            }
        } else { None };
        self.video_preview = video;
        self.previewing_media = Some(index);
        cx.notify();
    }

    fn remove_media(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.draft.is_busy() || index >= self.media.len() { return; }
        if self.previewing_media == Some(index) { self.previewing_media = None; self.video_preview = None; }
        else if self.previewing_media.is_some_and(|selected| selected > index) { self.previewing_media = self.previewing_media.map(|selected| selected - 1); }
        self.media.remove(index);
        self.draft.media_errors.clear();
        cx.notify();
    }

    fn add_paths(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        if self.draft.is_busy() || self.media_loading { return; }
        self.media_loading = true;
        let cancel = self.cancel.clone();
        let work = cx.background_executor().spawn(async move { paths.into_iter().take(FEEDBACK_MEDIA_LIMIT + 1).map(|path| native_feedback_file(&path, &cancel)).collect::<Vec<_>>() });
        self.media_task = Some(cx.spawn(async move |weak, cx| {
            let items = work.await;
            let _ = weak.update(cx, |this, cx| { this.media_loading = false; this.add_media_items(items, cx); });
        }));
        cx.notify();
    }

    fn pick_media(&mut self, cx: &mut Context<Self>) {
        if self.draft.is_busy() || self.media_loading { return; }
        self.media_loading = true;
        let pick = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        self.media_task = Some(cx.spawn(async move |weak, cx| {
            match pick.await {
                Ok(Ok(Some(paths))) => { let _ = weak.update(cx, |this, cx| { this.media_loading = false; this.add_paths(paths, cx); }); }
                Ok(Ok(None)) => { let _ = weak.update(cx, |this, cx| { this.media_loading = false; cx.notify(); }); }
                result => { let _ = weak.update(cx, |this, cx| { this.media_loading = false; this.error = Some(format!("{result:?}")); cx.notify(); }); }
            }
        }));
    }

    fn paste_media(&mut self, cx: &mut Context<Self>) -> bool {
        if self.draft.is_busy() || self.media_loading { return false; }
        let Some(clipboard) = cx.read_from_clipboard() else { return false; };
        let mut items = Vec::new();
        let mut paths = Vec::new();
        for entry in clipboard.entries {
            match entry {
                gpui_kit::ClipboardEntry::Image(image) => {
                    let mime = image.format.mime_type().to_string();
                    let name = format!("clipboard-{}.{}", self.media.len() + items.len() + 1, image.format.extension());
                    items.push(Ok(NativeFeedbackMedia { name, mime, bytes: image.bytes.clone(), preview: Some(Arc::new(image)) }));
                }
                gpui_kit::ClipboardEntry::ExternalPaths(external) => paths.extend(external.paths().iter().cloned()),
                _ => {}
            }
        }
        let consumed = !items.is_empty() || !paths.is_empty();
        if !items.is_empty() { self.add_media_items(items, cx); }
        if !paths.is_empty() { self.add_paths(paths, cx); }
        consumed
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.draft.can_submit() || self.account_loading || self.media_loading { return; }
        if !self.draft.validate_contact() { self.contact.update(cx, |input, cx| input.focus(window, cx)); cx.notify(); return; }
        let Some(http) = self.http.clone() else { self.error = Some(t(self.locale, "feedback.globalSubmitFailed").to_string()); cx.notify(); return; };
        let mut attachments = self.media.iter().map(|item| FeedbackAttachment::Media { name: item.name.clone(), mime: item.mime.clone(), bytes: item.bytes.clone() }).collect::<Vec<_>>();
        if let Some(session_id) = &self.draft.upload_session_id { attachments.push(FeedbackAttachment::Session { session_id: session_id.clone() }); }
        if self.draft.include_diagnostics { attachments.push(FeedbackAttachment::Diagnostics); }
        let contact = parse_feedback_contact(&self.draft.contact).value;
        let mut body = json!({ "kind": "global", "source": self.target.source, "category": self.draft.category, "content": self.draft.description.trim(), "client": "desktop", "upload_session": self.draft.upload_session_id.is_some(), "upload_logs": self.draft.include_diagnostics });
        if let Some(contact) = &contact { body["contact"] = json!(contact); }
        if let Some(session) = &self.target.session_id { body["session_id"] = json!(session); }
        let locale = self.locale;
        let session = self.target.session_id.clone();
        let cancel = self.cancel.clone();
        let account_id = self.account_id.clone();
        let work = cx.background_executor().spawn(async move {
            let current = crate::apps::desktop::src::renderer::lib::feedbackReceipt::native_feedback_account_id(&http, None, &cancel)?;
            if account_id.as_deref().is_some_and(|account| account != current) { return Err("Feedback account changed".to_string()); }
            crate::apps::desktop::src::renderer::lib::feedbackReceipt::submit_native_feedback_with_identity(http, body, attachments, session, true, locale, cancel)
        });
        self.draft.submission = Submission::Submitting;
        self.error = None;
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = work.await;
            let _ = weak.update(cx, |this, cx| {
                this.draft.submission = Submission::Editing;
                match result {
                    Ok((feedback_id, account_id)) => {
                        let mut host = crate::apps::desktop::src::renderer::composables::useDesktopFeedback::DesktopFeedbackHost::default();
                        crate::apps::desktop::src::renderer::composables::useDesktopFeedback::persist_saved_contact(&mut host, Some(&account_id), contact.as_deref());
                        this.draft.submit(feedback_id);
                        this.close(cx);
                    }
                    Err(error) => { this.draft.submission = Submission::Failed { message_key: "feedback.globalSubmitFailed".to_string() }; this.error = Some(error); }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for NativeGlobalFeedbackView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Checkbox, Dialog};
        let th = theme();
        let locale = self.locale;
        let busy = self.draft.is_busy();
        let generation = self.http.as_ref().map(|http| super::FeedbackLogin::completed_generation(http, None)).unwrap_or(0);
        if generation != self.login_generation && !busy {
            self.login_generation = generation;
            self.account_loading = true;
            self.error = None;
            self.load_account(_window, cx);
        }
        let mut body = div().flex().flex_col().gap_3();
        let mut categories = div().flex().gap_2();
        for category in FEEDBACK_CATEGORIES {
            let category = *category;
            categories = categories.child(div().id(format!("feedback-category-{category}")).px(px(9.)).py(px(5.)).rounded_full().border_1().border_color(if self.draft.category == category { th.accent } else { th.line })
                .text_size(px(12.)).text_color(th.text).child(t(locale, &format!("feedback.categories.{category}")))
                .when(!busy, |button| button.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    this.draft.category = category.to_string(); let placeholder = t(this.locale, &format!("feedback.placeholders.{category}")).to_string(); this.description.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx)); cx.notify();
                }))));
        }
        body = body.child(categories).child(div().flex().justify_between().child(t(locale, "feedback.description")).child(format!("{} / 2000", self.draft.description.encode_utf16().count())))
            .child(Textarea::new(&self.description).disabled(busy).w_full());
        let mut media = div().flex().flex_wrap().gap_2();
        for (index, item) in self.media.iter().enumerate() {
            let mut tile = div().id(("feedback-media", index)).w(px(92.)).flex().flex_col().gap_1().rounded(px(8.)).p(px(5.)).border_1().border_color(th.line)
                .when(!busy, |tile| tile.cursor_pointer().on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| { cx.stop_propagation(); this.preview_media(index, window, cx); })));
            if let Some(image) = &item.preview { tile = tile.child(img(image.clone()).w(px(80.)).h(px(64.)).object_fit(ObjectFit::Contain)); }
            else { tile = tile.child(div().w(px(80.)).h(px(64.)).flex().items_center().justify_center().child("▶")); }
            tile = tile.child(div().text_size(px(10.)).truncate().child(item.name.clone()));
            if !busy { tile = tile.child(div().cursor_pointer().text_size(px(11.)).text_color(th.muted).child(t(locale, "feedback.removeMedia").replace("{name}", &item.name)).on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| { cx.stop_propagation(); this.remove_media(index, cx); }))); }
            media = media.child(tile);
        }
        if self.media.len() < FEEDBACK_MEDIA_LIMIT && !busy {
            let weak = cx.weak_entity();
            media = media.child(Button::NativeButton::new("feedback-media-add", Button::Props { disabled: self.media_loading, loading: self.media_loading, variant: "secondary".into(), ..Default::default() }, "+").label(t(locale, "feedback.dropTitle"))
                .on_click(move |_, cx| { let _ = weak.update(cx, |this, cx| this.pick_media(cx)); }));
        }
        body = body.child(media);
        if let Some(view) = &self.video_preview {
            if let Err(error) = view.read(cx).set_visible(!super::FeedbackLogin::login_open()) { self.error = Some(error.to_string()); }
            body = body.child(div().w_full().h(px(220.)).child(view.clone()));
        } else if let Some(image) = self.previewing_media.and_then(|index| self.media.get(index)).and_then(|item| item.preview.clone()) {
            body = body.child(img(image).w_full().h(px(220.)).object_fit(ObjectFit::Contain));
        }
        for error in &self.draft.media_errors { body = body.child(div().text_size(px(12.)).text_color(th.danger).child(if error.starts_with("feedback.") { t(locale, error).to_string() } else { error.clone() })); }
        body = body.child(Textarea::new(&self.contact).disabled(busy).w_full());
        if self.draft.contact_invalid { body = body.child(div().text_size(px(12.)).text_color(th.danger).child(t(locale, "feedback.invalidContact"))); }
        if let Some(session) = self.target.session_id.clone() {
            let weak = cx.weak_entity();
            body = body.child(Checkbox::NativeCheckbox::new("feedback-include-session", Checkbox::Props { modelValue: self.draft.upload_session_id.is_some(), disabled: busy, label: t(locale, "feedback.includeSession").to_string(), ..Default::default() })
                .on_change(move |checked, _, cx| { let _ = weak.update(cx, |this, cx| { this.draft.upload_session_id = checked.then(|| session.clone()); cx.notify(); }); }));
        }
        let weak = cx.weak_entity();
        body = body.child(Checkbox::NativeCheckbox::new("feedback-include-diagnostics", Checkbox::Props { modelValue: self.draft.include_diagnostics, disabled: busy, label: t(locale, "feedback.includeDiagnostics").to_string(), ..Default::default() })
            .on_change(move |checked, _, cx| { let _ = weak.update(cx, |this, cx| { this.draft.include_diagnostics = checked; cx.notify(); }); }))
            .child(div().text_size(px(11.)).text_color(th.muted).child(t(locale, "feedback.dataUse")))
            .child(super::FeedbackGuideLink::feedback_guide_link_el(t(locale, "fb.learn_more"), false, if locale == Locale::Zh { "zh" } else { "en" }));
        if let Some(error) = &self.error { body = body.child(div().id("feedback-error").role(gpui_kit::Role::Alert).text_size(px(12.)).text_color(th.danger).child(error.clone())); }
        let cancel = cx.weak_entity();
        let submit = cx.weak_entity();
        let login = cx.weak_entity();
        let mut footer = div().flex().gap_2();
        if self.account_id.is_none() && !self.account_loading {
            footer = footer.child(Button::NativeButton::new("feedback-login", Button::Props { disabled: busy, variant: "secondary".into(), ..Default::default() }, t(locale, "login.oauth_title"))
                .on_click(move |_, cx| { let _ = login.update(cx, |this, cx| { if let Some(http) = &this.http { super::FeedbackLogin::request_login(http, None); } cx.refresh_windows(); }); }));
        }
        footer = footer.child(Button::NativeButton::new("feedback-cancel", Button::Props { disabled: busy, variant: "secondary".into(), ..Default::default() }, t(locale, "common.cancel"))
            .on_click(move |_, cx| { let _ = cancel.update(cx, |this, cx| this.close(cx)); }))
            .child(Button::NativeButton::new("feedback-submit", Button::Props { disabled: !self.draft.can_submit() || self.account_loading || self.media_loading, loading: busy, ..Default::default() }, t(locale, self.draft.submit_button_label_key()))
                .on_click(move |window, cx| { let _ = submit.update(cx, |this, cx| this.submit(window, cx)); }));
        let close = cx.weak_entity();
        let focus = self.description.read(cx).focus_handle(cx);
        Dialog::NativeDialog::new("global-feedback-dialog", Dialog::Props { open: true, title: t(locale, "feedback.send").to_string(), closeOnEsc: !busy, closeOnOverlay: !busy, hideClose: busy, ..Default::default() },
            body.on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| { cx.stop_propagation(); this.add_paths(paths.paths().to_vec(), cx); }))
                .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key.eq_ignore_ascii_case("v") && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform) && this.paste_media(cx) { window.prevent_default(); cx.stop_propagation(); }
                })))
            .initial_focus(&focus).foot(footer).on_update_open(move |open, _, cx| { if !open { let _ = close.update(cx, |this, cx| this.close(cx)); } })
    }
}

impl Desktop {
    pub(crate) fn open_native_global_feedback(&mut self, source: &str, cx: &mut Context<Self>) {
        let generation = NATIVE_FEEDBACK_GENERATION.with(|generation| { let value = generation.get().wrapping_add(1); generation.set(value); value });
        NATIVE_FEEDBACK_TARGET.with_borrow_mut(|target| {
            if target.is_none() { *target = Some(NativeFeedbackTarget { owner: cx.entity_id(), session_id: self.selected.clone(), source: source.to_string(), generation }); }
        });
        self.show_user_menu = false;
        cx.notify();
    }

    pub(crate) fn native_global_feedback_modal_el(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let target = NATIVE_FEEDBACK_TARGET.with_borrow(|target| target.as_ref().filter(|target| target.owner == cx.entity_id()).cloned())?;
        let owner = cx.weak_entity();
        let locale = self.locale();
        let view = window.use_keyed_state(("global-feedback-view", target.generation), cx, |window, cx| NativeGlobalFeedbackView::new(owner, target, locale, window, cx));
        Some(view.into_any_element())
    }
}

pub(crate) fn native_global_feedback_open() -> bool { NATIVE_FEEDBACK_TARGET.with_borrow(|target| target.is_some()) }
