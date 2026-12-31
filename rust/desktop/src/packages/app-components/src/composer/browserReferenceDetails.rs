//! Port of `packages/app-components/src/composer/browserReferenceDetails.ts` and `BrowserReferenceDetails.vue`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::composer::browserReferences::BrowserReferenceEditResult;
use crate::packages::app_composer::src::features::attachment::entry::parse_attachment_thumbnail_url;
use crate::packages::app_composer::src::features::browser_reference::time::browser_capture_time;
use crate::packages::app_core::src::lib::browserReference::{
    parse_browser_capture, parse_browser_reference, BrowserCapture, BrowserCaptureTarget, BrowserReference,
};
use crate::packages::app_i18n::src::i18n::{t, tr_fmt_named, Locale};
use crate::prelude::*;
use serde_json::Value;

pub const TS_SOURCE: &str = "packages/app-components/src/composer/browserReferenceDetails.ts";
pub const VUE_SOURCE: &str = "packages/app-components/src/composer/BrowserReferenceDetails.vue";
pub const TS_LINES: usize = 45;
pub const VUE_LINES: usize = 88;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceDetailsInput {
    pub reference: Value,
    pub capture: Value,
    pub thumbnail: Option<String>,
    pub read_only: Option<bool>,
    pub can_retry: Option<bool>,
    pub screenshot_state: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReferenceDetailsState {
    pub id: u64,
    pub reference: BrowserReference,
    pub capture: BrowserCapture,
    pub thumbnail: Option<String>,
    pub read_only: bool,
    pub screenshot_state: Option<Value>,
    pub can_retry: bool,
}

pub struct BrowserReferenceDetails {
    pub state: Option<BrowserReferenceDetailsState>,
    next_id: u64,
    last_scope: String,
    resolve: Option<Box<dyn FnOnce(Option<BrowserReferenceEditResult>)>>,
    completed: Vec<(u64, Option<BrowserReferenceEditResult>)>,
}

impl BrowserReferenceDetails {
    pub fn new(scope: impl Into<String>) -> Self {
        Self { state: None, next_id: 0, last_scope: scope.into(), resolve: None, completed: Vec::new() }
    }

    pub fn open(&mut self, input: BrowserReferenceDetailsInput) -> Option<&BrowserReferenceDetailsState> {
        self.close();
        let Some(capture) = parse_browser_capture(&input.capture) else {
            return None;
        };
        let Some(reference) = parse_browser_reference(&input.reference) else {
            return None;
        };
        let thumbnail = input
            .thumbnail
            .as_ref()
            .and_then(|t| parse_attachment_thumbnail_url(&Value::String(t.clone())));
        self.next_id += 1;
        self.state = Some(BrowserReferenceDetailsState {
            id: self.next_id,
            reference,
            capture,
            thumbnail,
            read_only: input.read_only.unwrap_or(false),
            screenshot_state: input.screenshot_state,
            can_retry: input.can_retry.unwrap_or(false),
        });
        self.state.as_ref()
    }

    pub fn open_with_callback(&mut self, input: BrowserReferenceDetailsInput,
        resolve: impl FnOnce(Option<BrowserReferenceEditResult>) + 'static) -> Option<&BrowserReferenceDetailsState> {
        if self.open(input).is_none() { resolve(None); return None; }
        self.resolve = Some(Box::new(resolve));
        self.state.as_ref()
    }

    pub fn take_completed(&mut self) -> Vec<(u64, Option<BrowserReferenceEditResult>)> {
        std::mem::take(&mut self.completed)
    }

    pub fn finish(&mut self, id: u64, result: Option<&BrowserReferenceEditResult>) {
        let current = match self.state.take() {
            Some(current) if current.id == id => current,
            Some(other) => {
                self.state = Some(other);
                return;
            }
            None => return,
        };
        let done = self.resolve.take();
        let resolved = if current.read_only || result.is_none() {
            None
        } else {
            let result = result.unwrap();
            let capture_is_region = matches!(current.capture.target, BrowserCaptureTarget::Region { .. });
            Some(BrowserReferenceEditResult {
                comment: result.comment.clone(),
                locate: false,
                retry_screenshot: Some(current.can_retry && result.retry_screenshot == Some(true)),
                include_screenshot: if capture_is_region {
                    Some(true)
                } else {
                    result.include_screenshot.or(current.reference.include_screenshot)
                },
            })
        };
        if let Some(done) = done { done(resolved); }
        else { self.completed.push((id, resolved)); }
    }

    pub fn close(&mut self) {
        if let Some(state) = self.state.as_ref() {
            let id = state.id;
            self.finish(id, None);
        }
    }

    pub fn sync_scope(&mut self, scope: &str) {
        if scope != self.last_scope {
            self.last_scope = scope.to_string();
            self.close();
        }
    }

    pub fn on_scope_dispose(&mut self) {
        self.close();
    }
}

impl Drop for BrowserReferenceDetails {
    fn drop(&mut self) { self.close(); }
}

pub fn browser_reference_screenshot_status(state: &BrowserReferenceDetailsState, locale: Locale) -> String {
    if state.read_only {
        return String::new();
    }
    let Some(screenshot_state) = state.screenshot_state.as_ref().and_then(Value::as_str) else {
        return String::new();
    };
    if screenshot_state == "uploading" {
        return t(locale, "browserReference.screenshotUploading").to_string();
    }
    t(
        locale,
        if state.can_retry {
            "browserReference.screenshotFailed"
        } else {
            "browserReference.screenshotUnavailable"
        },
    )
    .to_string()
}

pub fn browser_reference_details_el(
    state: &BrowserReferenceDetailsState,
    comment: &str,
    include_screenshot: bool,
    locale: Locale,
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
    let status = browser_reference_screenshot_status(state, locale);
    let captured_label = tr_fmt_named(
        locale,
        t(locale, "browserReference.capturedAt"),
        &[("time", browser_capture_time(&state.capture.captured_at))],
    );
    let mut body = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .rounded(px(12.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(th.text_strong)
                .child(state.capture.label.clone()),
        );
    if !status.is_empty() {
        body = body.child(div().text_size(px(12.)).text_color(th.warning).child(status));
    }
    body = body.child(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(th.muted)
            .child(captured_label)
            .child(state.capture.page.title.clone())
            .child(state.capture.page.url.clone()),
    );
    if state.capture.screenshot.is_some() {
        let is_region = matches!(state.capture.target, BrowserCaptureTarget::Region { .. });
        let checked = is_region || include_screenshot;
        let label = t(
            locale,
            if is_region {
                "browserReference.regionScreenshot"
            } else {
                "browserReference.includeScreenshot"
            },
        )
        .to_string();
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(if state.read_only || is_region { th.faint } else { th.text })
                .child(if checked { "☑" } else { "☐" })
                .child(label),
        );
    }
    body = body.child(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(t(locale, "browserReference.comment").to_string()),
            )
            .child(
                div()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(if comment.encode_utf16().count() > 10_000 { th.danger } else { th.line })
                    .bg(th.sunken)
                    .p(px(8.))
                    .text_size(px(12.))
                    .text_color(if comment.is_empty() { th.faint } else { th.text })
                    .child(if comment.is_empty() {
                        t(locale, "browserReference.commentPlaceholder").to_string()
                    } else {
                        comment.to_string()
                    }),
            ),
    );
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        body = body.child(foot);
    }
    body
}

type NativeBrowserReferenceCallback = std::rc::Rc<dyn Fn(Option<BrowserReferenceEditResult>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NativeBrowserReferenceEditor {
    id: ElementId,
    label: String,
    scope: String,
    details: BrowserReferenceDetailsState,
    locale: Locale,
    resolve: NativeBrowserReferenceCallback,
}

impl NativeBrowserReferenceEditor {
    pub fn new(id: impl Into<ElementId>, label: impl Into<String>, scope: impl Into<String>, details: BrowserReferenceDetailsState, locale: Locale,
        resolve: impl Fn(Option<BrowserReferenceEditResult>, &mut Window, &mut App) + 'static) -> Self {
        Self { id: id.into(), label: label.into(), scope: scope.into(), details, locale, resolve: std::rc::Rc::new(resolve) }
    }
}

struct NativeBrowserReferenceEditing {
    open: bool,
    scope: String,
    details: BrowserReferenceDetailsState,
    comment: String,
    include_screenshot: bool,
    input: Entity<gpui_kit::component::input::TextareaState>,
    resolve: NativeBrowserReferenceCallback,
}

impl NativeBrowserReferenceEditing {
    fn save(&mut self, retry: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open || self.details.read_only || self.comment.encode_utf16().count() > 10_000 { return; }
        self.open = false;
        let region = matches!(self.details.capture.target, BrowserCaptureTarget::Region { .. });
        (self.resolve)(Some(BrowserReferenceEditResult { comment: self.comment.clone(), locate: false,
            retry_screenshot: Some(retry && self.details.can_retry && self.details.screenshot_state.as_ref().and_then(Value::as_str) == Some("failed")),
            include_screenshot: Some(region || self.include_screenshot) }), window, cx);
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.open) { return; }
        (self.resolve)(None, window, cx); cx.notify();
    }
}

impl RenderOnce for NativeBrowserReferenceEditor {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Checkbox, Dialog, Link, Textarea as NativeTextarea};
        let state = window.use_keyed_state(self.id.clone(), cx, |window, cx| {
            let input = cx.new(|cx| gpui_kit::component::input::TextareaState::new(window, cx).auto_grow(3, 10));
            cx.on_release_in(window, |state: &mut NativeBrowserReferenceEditing, window, cx| {
                if std::mem::take(&mut state.open) { (state.resolve)(None, window, cx); }
            }).detach();
            NativeBrowserReferenceEditing { open: false, scope: self.scope.clone(), comment: self.details.reference.comment.clone().unwrap_or_default(),
                include_screenshot: matches!(self.details.capture.target, BrowserCaptureTarget::Region { .. }) || self.details.reference.include_screenshot != Some(false),
                details: self.details.clone(), input, resolve: self.resolve.clone() }
        });
        state.update(cx, |state, cx| {
            if state.scope != self.scope || state.details.reference.id != self.details.reference.id {
                state.close(window, cx); state.scope = self.scope;
            }
            state.details = self.details.clone(); state.resolve = self.resolve;
        });
        let native = state.read(cx);
        let open = native.open;
        let comment = native.comment.clone();
        let included = native.include_screenshot;
        let input = native.input.clone();
        let edit = state.downgrade();
        let details = self.details;
        let locale = self.locale;
        let th = theme();
        let mut root = div().id(self.id).relative().child(Button::NativeButton::new("reference", Button::Props { variant: "ghost".into(), size: "xs".into(), ..Default::default() }, self.label)
            .on_click(move |_, cx| { let _ = edit.update(cx, |state, cx| {
                state.comment = state.details.reference.comment.clone().unwrap_or_default();
                state.include_screenshot = matches!(state.details.capture.target, BrowserCaptureTarget::Region { .. }) || state.details.reference.include_screenshot != Some(false);
                state.open = true; cx.notify();
            }); }));
        if open {
            let mut body = div().flex().flex_col().gap(px(12.));
            let status = browser_reference_screenshot_status(&details, locale);
            if !status.is_empty() { body = body.child(div().id("screenshot-status").role(Role::Status).text_color(th.warning).text_size(px(13.)).child(status)); }
            body = body.child(div().text_color(th.muted).text_size(px(13.)).child(tr_fmt_named(locale, t(locale, "browserReference.capturedAt"),
                &[("time", browser_capture_time(&details.capture.captured_at))])))
                .child(details.capture.page.title.clone())
                .child(Link::NativeLink::new("page", Link::Props { href: details.capture.page.url.clone(), external: true, ..Default::default() }, details.capture.page.url.clone()));
            if let Some(thumbnail) = details.thumbnail.clone() {
                let image = if thumbnail.starts_with("http:") || thumbnail.starts_with("https:") || thumbnail.starts_with("data:") { img(SharedString::from(thumbnail)) }
                    else { img(PathBuf::from(thumbnail)) };
                body = body.child(image.max_w_full().max_h(px(280.)).object_fit(ObjectFit::Contain).rounded(px(4.)));
            }
            if details.capture.screenshot.is_some() {
                let changed = state.downgrade();
                let region = matches!(details.capture.target, BrowserCaptureTarget::Region { .. });
                body = body.child(Checkbox::NativeCheckbox::new("screenshot", Checkbox::Props { modelValue: region || included, disabled: region || details.read_only,
                    label: t(locale, if region { "browserReference.regionScreenshot" } else { "browserReference.includeScreenshot" }).into(), ..Default::default() })
                    .on_change(move |value, _, cx| { let _ = changed.update(cx, |state, cx| { state.include_screenshot = value; cx.notify(); }); }));
            }
            let changed = state.downgrade();
            let shortcut = state.downgrade();
            body = body.child(div().flex().flex_col().gap(px(4.)).child(t(locale, "browserReference.comment").to_string())
                .child(NativeTextarea::NativeTextarea::new("comment", NativeTextarea::Props { modelValue: comment.clone(), readonly: details.read_only,
                    placeholder: t(locale, "browserReference.commentPlaceholder").into(), error: comment.encode_utf16().count() > 10_000, ..Default::default() }).state(&input)
                    .on_input(move |value, _, cx| { let _ = changed.update(cx, |state, cx| { state.comment = value; cx.notify(); }); })
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "enter" && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform) {
                            let _ = shortcut.update(cx, |state, cx| state.save(false, window, cx)); window.prevent_default(); cx.stop_propagation();
                        }
                    })));
            let mut footer = div().flex().justify_end().gap(px(8.));
            if !details.read_only && details.can_retry && details.screenshot_state.as_ref().and_then(Value::as_str) == Some("failed") {
                let retry = state.downgrade();
                footer = footer.child(Button::NativeButton::new("retry", Button::Props { variant: "secondary".into(), ..Default::default() }, t(locale, "browserReference.retryScreenshot").to_string())
                    .on_click(move |window, cx| { let _ = retry.update(cx, |state, cx| state.save(true, window, cx)); }));
            }
            let cancel = state.downgrade();
            footer = footer.child(Button::NativeButton::new("cancel", Button::Props { variant: "secondary".into(), ..Default::default() },
                t(locale, if details.read_only { "common.close" } else { "common.cancel" }).to_string())
                .on_click(move |window, cx| { let _ = cancel.update(cx, |state, cx| state.close(window, cx)); }));
            if !details.read_only {
                let save = state.downgrade();
                footer = footer.child(Button::NativeButton::new("save", Button::Props { disabled: comment.encode_utf16().count() > 10_000, ..Default::default() }, t(locale, "browserReference.save").to_string())
                    .on_click(move |window, cx| { let _ = save.update(cx, |state, cx| state.save(false, window, cx)); }));
            }
            let close = state.downgrade();
            root = root.child(Dialog::NativeDialog::new("details", Dialog::Props { open: true, title: details.capture.label,
                initialFocus: json!(if details.read_only { "button" } else { "textarea" }), ..Default::default() }, body).foot(footer)
                .on_close(move |window, cx| { let _ = close.update(cx, |state, cx| state.close(window, cx)); }));
        }
        root
    }
}

impl Desktop {
    pub fn browser_reference_editor(&self, reference_id: &str, label: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let reference = self.browser_references.iter().find(|reference| reference.id == reference_id)?.clone();
        let capture = self.browser_captures.iter().find(|capture| capture.id == reference.capture_id)?.clone();
        let parsed = parse_browser_capture(&capture.to_wire_json())?;
        let asset = self.browser_annotation_asset_path(&capture.id);
        let uploaded = self.browser_capture_uploads.contains_key(&self.attachment_origin().media_key(&capture.id));
        let uploading = !uploaded && self.uploads_in_flight > 0;
        let details = BrowserReferenceDetailsState { id: 0, reference: BrowserReference { id: reference.id.clone(), capture_id: reference.capture_id,
            comment: reference.comment, include_screenshot: reference.include_screenshot }, capture: parsed,
            thumbnail: asset.is_file().then(|| asset.to_string_lossy().to_string()), read_only: false,
            screenshot_state: if capture.screenshot.is_none() || uploaded { None } else { Some(json!(if uploading { "uploading" } else { "failed" })) },
            can_retry: capture.screenshot.is_some() && asset.is_file() && !uploading };
        let desktop = cx.entity().downgrade();
        let expected_origin = self.attachment_origin();
        let scope = format!("{}:{}", expected_origin.scope_key(), expected_origin.generation);
        let id = reference.id;
        Some(NativeBrowserReferenceEditor::new(SharedString::from(format!("browser-reference:{scope}:{id}")), label, scope, details, self.locale(), move |result, _, cx| {
            let Some(result) = result else { return; };
            let _ = desktop.update(cx, |desktop, cx| {
                if !desktop.attachment_origin().accepts(&expected_origin) { return; }
                if let Some(reference) = desktop.browser_references.iter_mut().find(|reference| reference.id == id) {
                    reference.comment = (!result.comment.is_empty()).then_some(result.comment);
                    reference.include_screenshot = if capture.is_region { Some(true) } else { result.include_screenshot };
                }
                if result.retry_screenshot == Some(true) && asset.is_file() { desktop.enqueue_attachment_upload(asset.to_string_lossy().to_string()); }
                desktop.browser_annotation_sync_markers(cx); cx.notify();
            });
        }).into_any_element())
    }
}

fn use_browser_reference_details(scope: &str) -> String {
    scope.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn formats_screenshot_status_like_vue() {
        let mut details = BrowserReferenceDetails::new("s1");
        let state = details
            .open(BrowserReferenceDetailsInput {
                reference: json!({"id": "ref-1", "captureId": "cap-1"}),
                capture: capture_json(),
                thumbnail: None,
                read_only: Some(false),
                can_retry: Some(true),
                screenshot_state: Some(json!("uploading")),
            })
            .unwrap();
        assert_eq!(
            browser_reference_screenshot_status(state, Locale::En),
            t(Locale::En, "browserReference.screenshotUploading")
        );
        let mut failed = state.clone();
        failed.screenshot_state = Some(json!("failed"));
        assert_eq!(
            browser_reference_screenshot_status(&failed, Locale::En),
            t(Locale::En, "browserReference.screenshotFailed")
        );
        failed.can_retry = false;
        assert_eq!(
            browser_reference_screenshot_status(&failed, Locale::En),
            t(Locale::En, "browserReference.screenshotUnavailable")
        );
        failed.read_only = true;
        assert!(browser_reference_screenshot_status(&failed, Locale::En).is_empty());
    }

    fn capture_json() -> Value {
        json!({
            "version": 1,
            "id": "cap-1",
            "ordinal": 1,
            "label": "Example",
            "capturedAt": "2026-01-01T00:00:00.000Z",
            "page": {"url": "https://example.com", "title": "Example"},
            "target": {"kind": "region", "bounds": {"x": 0, "y": 0, "width": 10, "height": 10}},
            "viewport": {"width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "zoomFactor": 1, "devicePixelRatio": 1}
        })
    }

    #[core::prelude::v1::test]
    fn opens_and_finishes_with_region_screenshot_rules() {
        let mut details = BrowserReferenceDetails::new("s1");
        let state = details
            .open(BrowserReferenceDetailsInput {
                reference: json!({"id": "ref-1", "captureId": "cap-1", "includeScreenshot": false}),
                capture: capture_json(),
                thumbnail: None,
                read_only: None,
                can_retry: Some(true),
                screenshot_state: None,
            })
            .unwrap();
        assert_eq!(state.id, 1);
        assert!(!state.read_only);
        let result = BrowserReferenceEditResult {
            comment: "note".into(),
            locate: true,
            retry_screenshot: Some(true),
            include_screenshot: Some(false),
        };
        details.finish(1, Some(&result));
        assert!(details.state.is_none());
        let mut details2 = BrowserReferenceDetails::new("s1");
        let received = std::sync::Arc::new(std::sync::Mutex::new(None)); let received_slot = received.clone();
        details2.open(BrowserReferenceDetailsInput {
            reference: json!({"id": "ref-1", "captureId": "cap-1"}),
            capture: capture_json(),
            thumbnail: None,
            read_only: None,
            can_retry: Some(true),
            screenshot_state: None,
        });
        details2.resolve = Some(Box::new(move |value| { *received_slot.lock().unwrap() = value.map(|v| v.include_screenshot); }));
        details2.finish(1, Some(&result));
        assert_eq!(*received.lock().unwrap(), Some(Some(true)));
        assert!(details2.open(BrowserReferenceDetailsInput {
            reference: json!({"id": "bad"}),
            capture: capture_json(),
            thumbnail: None,
            read_only: None,
            can_retry: None,
            screenshot_state: None,
        }).is_none());
        details2.sync_scope("s2");
        assert!(details2.state.is_none());
    }
}