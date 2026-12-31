//! Runtime environment dialog logic (renderer/settings/RuntimeEnvironmentDialog.vue + useRuntimeEnvironment.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::collections::BTreeMap;

pub type RuntimeEnvironmentOverrides = BTreeMap<String, String>;

pub fn format_runtime_environment_overrides(overrides: &RuntimeEnvironmentOverrides) -> String {
    if overrides.is_empty() {
        return String::new();
    }
    let mut text = serde_json::to_string_pretty(overrides).unwrap_or_else(|_| "{}".to_string());
    text.push('\n');
    text
}

pub fn parse_draft_overrides_preview(raw_json: &str) -> Option<RuntimeEnvironmentOverrides> {
    let trimmed = raw_json.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Some(RuntimeEnvironmentOverrides::new());
    }
    let parsed: Value = serde_json::from_str(trimmed).ok()?;
    let obj = parsed.as_object()?;
    let only_envelope = obj
        .keys()
        .all(|key| key == "enabled" || key == "overrides");
    let source = if obj.contains_key("overrides") && only_envelope {
        obj.get("overrides")?.as_object()?
    } else {
        obj
    };
    let mut result = RuntimeEnvironmentOverrides::new();
    for (key, item) in source {
        if !shared_runtime_environment::is_runtime_environment_key(key) {
            return None;
        }
        if item.is_null() {
            continue;
        }
        let value = item.as_str()?.trim();
        if value.is_empty() {
            continue;
        }
        let normalized = if key == "KIMI_CODE_HOME" {
            shared_runtime_environment::normalize_portable_home_syntax(value)
                .unwrap_or_else(|| value.to_string())
        } else {
            value.to_string()
        };
        result.insert(key.clone(), normalized);
    }
    Some(result)
}

pub fn same_runtime_overrides(
    left: Option<&RuntimeEnvironmentOverrides>,
    right: &RuntimeEnvironmentOverrides,
) -> bool {
    let Some(left) = left else {
        return false;
    };
    shared_runtime_environment::RUNTIME_ENVIRONMENT_KEYS
        .iter()
        .all(|key| left.get(*key) == right.get(*key))
}

pub fn runtime_environment_dialog_el(overrides: &RuntimeEnvironmentOverrides, error: Option<&str>) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let preview = format_runtime_environment_overrides(overrides);
    div()
        .w(px(480.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_sm().text_color(th.text_strong).child("Runtime Environment"))
        .child(
            div()
                .p(px(8.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.sidebar_bg)
                .text_xs()
                .text_color(th.text)
                .child(if preview.is_empty() { "{}".to_string() } else { preview }),
        )
        .when_some(error, |el, err| {
            el.child(div().text_xs().text_color(th.danger).child(err.to_string()))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
        use super::{format_runtime_environment_overrides, parse_draft_overrides_preview, same_runtime_overrides, RuntimeEnvironmentOverrides};

    #[core::prelude::v1::test]
    fn parses_envelopes_and_normalizes_home() {
        assert_eq!(parse_draft_overrides_preview("  "), Some(RuntimeEnvironmentOverrides::new()));
        let parsed = parse_draft_overrides_preview(
            r#"{"enabled": true, "overrides": {"KIMI_CODE_HOME": "$HOME/work", "KIMI_CODE_BASE_URL": " https://a.test "}}"#,
        )
        .unwrap();
        assert_eq!(parsed.get("KIMI_CODE_HOME").map(String::as_str), Some("~/work"));
        assert_eq!(parsed.get("KIMI_CODE_BASE_URL").map(String::as_str), Some("https://a.test"));
        assert!(parse_draft_overrides_preview("{\"UNKNOWN\": \"x\"}").is_none());
        assert!(parse_draft_overrides_preview("[]").is_none());
    }

    #[core::prelude::v1::test]
    fn formats_and_compares_overrides() {
        let mut map = RuntimeEnvironmentOverrides::new();
        assert_eq!(format_runtime_environment_overrides(&map), "");
        map.insert("KIMI_CODE_HOME".into(), "~/x".into());
        assert_eq!(
            format_runtime_environment_overrides(&map),
            "{\n  \"KIMI_CODE_HOME\": \"~/x\"\n}\n"
        );
        assert!(same_runtime_overrides(Some(&map), &map));
        assert!(!same_runtime_overrides(None, &map));
    }
}

pub fn initialize_from_state(
    overrides: &RuntimeEnvironmentOverrides,
    raw_json_on_error: Option<&str>,
) -> String {
    if let Some(raw) = raw_json_on_error {
        return raw.to_string();
    }
    format_runtime_environment_overrides(overrides)
}

pub fn same_overrides(
    left: Option<&RuntimeEnvironmentOverrides>,
    right: &RuntimeEnvironmentOverrides,
) -> bool {
    same_runtime_overrides(left, right)
}

pub fn format_failure(status: &str, code: Option<&str>, field: Option<&str>, message: Option<&str>) -> String {
    match status {
        "unavailable" => "Runtime environment unavailable".to_string(),
        "error" => format!("Save failed: {}", message.unwrap_or("unknown error")),
        "invalid" => match code.unwrap_or("") {
            "invalid-json" => format!("Invalid JSON: {}", message.unwrap_or("")),
            "invalid-shape" => "Invalid shape".to_string(),
            "empty-overrides" => "Empty overrides".to_string(),
            "unknown-key" => format!("Unknown key: {}", field.unwrap_or("")),
            "invalid-home" => "Invalid home path".to_string(),
            "invalid-url" => format!("Invalid URL for {}", field.unwrap_or("")),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

pub fn run_save_action(status: &str) -> (bool, Option<String>) {
    match status {
        "relaunching" | "saved" => (true, None),
        "cancelled" => (false, None),
        other => (false, Some(format_failure(other, None, None, None))),
    }
}

pub fn on_enable_or_save(submit_disabled: bool) -> bool {
    !submit_disabled
}

pub fn on_editor_keydown(key: &str, meta_key: bool, ctrl_key: bool) -> bool {
    (meta_key || ctrl_key) && key == "Enter"
}

pub fn on_switch_to_production(busy: bool) -> bool {
    !busy
}
use crate::apps::desktop::src::renderer::composables::useRuntimeEnvironment::{
    DesktopRuntimeEnvironmentBridge, RuntimeEnvironmentBridge, RuntimeEnvironmentController,
};
use crate::apps::desktop::src::shared::runtime_environment::{RuntimeEnvironmentSaveInput, RuntimeEnvironmentSaveResult, RuntimeEnvironmentValidationCode};
use crate::packages::app_core::src::api::daemon::http::{Http, HttpCancellation};

fn native_runtime_failure(locale: crate::i18n::Locale, result: &RuntimeEnvironmentSaveResult) -> String {
    let (key, field, detail) = match result {
        RuntimeEnvironmentSaveResult::Unavailable => ("settings.runtimeEnvironmentUnavailable", "", ""),
        RuntimeEnvironmentSaveResult::Error { error } => ("settings.runtimeEnvironmentSaveFailed", "", error.as_str()),
        RuntimeEnvironmentSaveResult::Invalid { code, message, field } => (
            match code {
                RuntimeEnvironmentValidationCode::InvalidJson => "settings.runtimeEnvironmentErrInvalidJson",
                RuntimeEnvironmentValidationCode::InvalidShape => "settings.runtimeEnvironmentErrInvalidShape",
                RuntimeEnvironmentValidationCode::EmptyOverrides => "settings.runtimeEnvironmentErrEmpty",
                RuntimeEnvironmentValidationCode::UnknownKey => "settings.runtimeEnvironmentErrUnknownKey",
                RuntimeEnvironmentValidationCode::InvalidHome => "settings.runtimeEnvironmentErrInvalidHome",
                RuntimeEnvironmentValidationCode::InvalidUrl => "settings.runtimeEnvironmentErrInvalidUrl",
            }, field.as_deref().unwrap_or(""), message.as_str(),
        ),
        _ => return String::new(),
    };
    crate::i18n::t(locale, key).replace("{field}", field).replace("{detail}", detail).replace("{error}", detail)
}

fn runtime_restart_prompt(http: &Http, cancellation: &HttpCancellation) -> Result<Option<crate::apps::desktop::src::main::app::quit_confirm::QuitConfirmPrompt>, String> {
    let sessions = http.request_timeout_cancellable("GET", "/api/v1/sessions?busy=true&page_size=100&archived=all", None, 40, cancellation)?;
    let items = sessions["items"].as_array().ok_or("Invalid busy sessions daemon response")?;
    let remote = http.request_timeout_cancellable("GET", "/api/v1/remote-control", None, 40, cancellation)?;
    let remote_control = match (remote["enabled"].as_bool(), remote["state"].as_str()) {
        (Some(true), Some("on")) | (_, Some("starting")) => true,
        (Some(false), Some("off" | "stopping")) => false,
        _ => return Err("Invalid remote-control daemon response".to_string()),
    };
    if items.is_empty() && !remote_control { return Ok(None); }
    Ok(Some(crate::apps::desktop::src::main::app::quit_confirm::QuitConfirmPrompt {
        purpose: "restart".to_string(),
        session_titles: items.iter().filter_map(|session| session["title"].as_str()).map(str::to_string).collect(),
        running_session_ids: items.iter().filter_map(|session| session["id"].as_str()).map(str::to_string).collect(),
        remote_control,
    }))
}

struct NativeRuntimeEnvironmentView {
    owner: WeakEntity<Desktop>,
    locale: crate::i18n::Locale,
    editor: Entity<TextareaState>,
    subscription: Subscription,
    controller: RuntimeEnvironmentController,
    error: Option<String>,
    cancellation: HttpCancellation,
    task: Option<Task<()>>,
}

impl Drop for NativeRuntimeEnvironmentView {
    fn drop(&mut self) { self.cancellation.cancel(); }
}

impl NativeRuntimeEnvironmentView {
    fn new(owner: WeakEntity<Desktop>, locale: crate::i18n::Locale, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut controller = RuntimeEnvironmentController::new();
        let mut bridge = DesktopRuntimeEnvironmentBridge::default();
        controller.refresh_state(Some(&mut bridge));
        let text = initialize_from_state(&controller.overrides, controller.raw_json_on_error.as_deref());
        let editor = cx.new(|cx| {
            let mut editor = TextareaState::new(window, cx).auto_grow(7, 14)
                .placeholder(crate::i18n::t(locale, "settings.runtimeEnvironmentPlaceholder"));
            editor.set_value(text, window, cx);
            editor
        });
        let subscription = cx.subscribe(&editor, |this: &mut Self, _, event, cx| {
            if matches!(event, InputEvent::Change) { this.error = None; cx.notify(); }
        });
        let error = controller.load_error.as_ref().map(|error| crate::i18n::t(locale, "settings.runtimeEnvironmentLoadFailed").replace("{error}", error));
        Self { owner, locale, editor, subscription, controller, error, cancellation: HttpCancellation::default(), task: None }
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.controller.busy { return; }
        let _ = self.owner.update(cx, |owner, cx| { owner.runtime_env_open = false; owner.runtime_env_invalid = None; cx.notify(); });
    }

    fn can_submit(&self, cx: &App) -> bool {
        let text = self.editor.read(cx).value().to_string();
        !self.controller.busy && self.controller.available && !text.trim().is_empty()
            && (!self.controller.applied_enabled || self.controller.load_error.is_some()
                || !same_runtime_overrides(parse_draft_overrides_preview(&text).as_ref(), &self.controller.overrides))
    }

    fn save(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.controller.busy || enabled && !self.can_submit(cx) { return; }
        let draft = self.editor.read(cx).value().to_string();
        let raw_json = if enabled { draft } else {
            match parse_draft_overrides_preview(&draft).filter(|overrides| !overrides.is_empty()) {
                Some(overrides) => format_runtime_environment_overrides(&overrides),
                None => format_runtime_environment_overrides(&self.controller.overrides),
            }
        };
        let input = RuntimeEnvironmentSaveInput { enabled, raw_json };
        let mut bridge = DesktopRuntimeEnvironmentBridge::default();
        let prepared = match bridge.prepare_save(&input) {
            Ok(prepared) => prepared,
            Err(error) => { self.error = Some(native_runtime_failure(self.locale, &error)); cx.notify(); return; }
        };
        let http = if prepared.needs_relaunch {
            match crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http() {
                Ok(http) => Some(http),
                Err(error) => { self.error = Some(error.message()); cx.notify(); return; }
            }
        } else { None };
        self.controller.busy = true;
        self.error = None;
        let cancellation = self.cancellation.clone();
        let window_handle = window.window_handle();
        let locale = self.locale;
        let query = cx.background_executor().spawn(async move {
            match http { Some(http) => runtime_restart_prompt(&http, &cancellation), None => Ok(None) }
        });
        self.task = Some(cx.spawn(async move |weak, cx| {
            let prompt = match query.await {
                Ok(prompt) => prompt,
                Err(error) => {
                    let _ = weak.update(cx, |this, cx| { this.controller.busy = false; this.error = Some(native_runtime_failure(this.locale, &RuntimeEnvironmentSaveResult::Error { error })); cx.notify(); });
                    return;
                }
            };
            if let Some(prompt) = prompt {
                use crate::apps::desktop::src::main::app::quit_confirm::{quit_confirm_dialog_options, QuitLocale};
                let options = quit_confirm_dialog_options(if locale == crate::i18n::Locale::Zh { QuitLocale::Zh } else { QuitLocale::En }, &prompt);
                let response = window_handle.update(cx, |_, window, cx| {
                    let labels = options["buttons"].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>();
                    window.prompt(gpui_kit::PromptLevel::Warning, options["message"].as_str().unwrap_or(""), options["detail"].as_str(), &labels, cx)
                });
                let confirmed = match response { Ok(response) => response.await == Ok(1), Err(_) => false };
                if !confirmed {
                    let _ = weak.update(cx, |this, cx| { this.controller.busy = false; cx.notify(); });
                    return;
                }
            }
            if weak.update(cx, |_, _| ()).is_err() { return; }
            let saved = cx.background_executor().spawn(async move { bridge.commit_save(prepared) }).await;
            let _ = weak.update(cx, |this, cx| {
                this.controller.busy = false;
                match saved {
                    Ok(RuntimeEnvironmentSaveResult::Saved { state } | RuntimeEnvironmentSaveResult::Relaunching { state }) => { this.controller.apply_state(&state); this.close(cx); }
                    Ok(RuntimeEnvironmentSaveResult::Cancelled) => {}
                    Ok(result) => this.error = Some(native_runtime_failure(this.locale, &result)),
                    Err(error) => this.error = Some(native_runtime_failure(this.locale, &RuntimeEnvironmentSaveResult::Error { error })),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for NativeRuntimeEnvironmentView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog};
        let th = theme();
        let locale = self.locale;
        let busy = self.controller.busy;
        let focus = self.editor.read(cx).focus_handle(cx);
        let mut body = div().flex().flex_col().gap_2().child(div().id("runtime-environment-editor").p(px(10.)).rounded(px(8.)).border_1()
            .border_color(if self.error.is_some() { th.danger } else { th.line }).bg(th.sunken)
            .child(Textarea::new(&self.editor).appearance(false).bordered(false).disabled(busy).w_full())
            .child(Dialog::NativeFocusRegistration::new("editor-focus", &focus, !busy))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key.eq_ignore_ascii_case("enter") && (event.keystroke.modifiers.control || event.keystroke.modifiers.platform) {
                    window.prevent_default(); cx.stop_propagation(); this.save(true, window, cx);
                }
            })));
        if let Some(error) = &self.error { body = body.child(div().id("runtime-environment-error").role(gpui_kit::Role::Alert).text_size(px(12.)).text_color(th.danger).child(error.clone())); }
        let mut footer = div().flex().items_center().gap_2().w_full();
        if self.controller.applied_enabled {
            let weak = cx.weak_entity();
            footer = footer.child(Button::NativeButton::new("runtime-production", Button::Props { disabled: busy, variant: "secondary".into(), ..Default::default() }, crate::i18n::t(locale, "settings.runtimeEnvironmentSwitchToProd"))
                .on_click(move |window, cx| { let _ = weak.update(cx, |this, cx| this.save(false, window, cx)); }));
        }
        let weak = cx.weak_entity();
        footer = footer.child(div().flex_1()).child(Button::NativeButton::new("runtime-save", Button::Props { disabled: !self.can_submit(cx), loading: busy, ..Default::default() }, crate::i18n::t(locale, if self.controller.applied_enabled { "settings.runtimeEnvironmentSave" } else { "settings.runtimeEnvironmentEnable" }))
            .on_click(move |window, cx| { let _ = weak.update(cx, |this, cx| this.save(true, window, cx)); }));
        let weak = cx.weak_entity();
        let head = div().flex().items_center().gap_2().child(crate::i18n::t(locale, "settings.runtimeEnvironmentTitle"))
            .when(self.controller.applied_enabled, |head| head.child(div().rounded_full().px(px(7.)).py(px(2.)).bg(th.sunken).text_size(px(11.)).text_color(th.muted).child(crate::i18n::t(locale, "settings.runtimeEnvironmentActiveBadge"))));
        Dialog::NativeDialog::new("runtime-environment-dialog", Dialog::Props {
            open: true, title: crate::i18n::t(locale, "settings.runtimeEnvironmentTitle").to_string(),
            panelStyle: json!({"width": "min(520px, 100%)"}),
            closeOnEsc: !busy, closeOnOverlay: !busy, hideClose: busy, ..Default::default()
        }, body).head(head).initial_focus(&focus).foot(footer).on_update_open(move |open, _, cx| {
            if !open { let _ = weak.update(cx, |this, cx| this.close(cx)); }
        })
    }
}

impl Desktop {
    pub(crate) fn native_runtime_environment_modal_el(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.runtime_env_open { return None; }
        let owner = cx.weak_entity();
        let locale = self.locale();
        let view = window.use_keyed_state("runtime-environment-view", cx, |window, cx| NativeRuntimeEnvironmentView::new(owner, locale, window, cx));
        Some(view.into_any_element())
    }
}
