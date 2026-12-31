//! Browser custom User-Agent and preset editor.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserUserAgentSettings.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::shared::browser_user_agent::{
    browser_user_agent_preset_name_error, browser_user_agent_presets,
    browser_user_agent_saved_presets_from, is_browser_custom_user_agent,
    BrowserUserAgentPresetNameError, BROWSER_USER_AGENT_MAX,
    BROWSER_USER_AGENT_PRESET_NAME_MAX, BROWSER_USER_AGENT_SAVED_PRESETS_MAX,
};
use crate::prelude::*;
use super::BrowserDeviceToolbar::browser_t;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserUserAgentSettings.vue";
pub const TS_LINES: usize = 573;

pub const TS_FUNCTIONS: &[&str] = &["plainSavedPresets", "patchApplied", "patchPreferences"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const DEFAULT_BROWSER_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Safari/537.36";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub snapshot: Value,
}

pub fn browser_user_agent_error(value: &str) -> Option<&'static str> {
    if is_browser_custom_user_agent(value) {
        return None;
    }
    if value.chars().count() > BROWSER_USER_AGENT_MAX {
        return Some("browser.settings.userAgentTooLong");
    }
    if value.contains(['\r', '\n']) {
        return Some("browser.settings.userAgentNewline");
    }
    Some("browser.settings.userAgentInvalid")
}

pub fn user_agent_preset_name_error_key(error: BrowserUserAgentPresetNameError) -> &'static str {
    match error {
        BrowserUserAgentPresetNameError::Full => "browser.settings.userAgentPresetsFull",
        BrowserUserAgentPresetNameError::TooLong => "browser.settings.userAgentPresetNameTooLong",
        BrowserUserAgentPresetNameError::Invalid => "browser.settings.userAgentPresetNameInvalid",
        BrowserUserAgentPresetNameError::Duplicate => "browser.settings.userAgentPresetNameDuplicate",
        BrowserUserAgentPresetNameError::Empty => "browser.settings.userAgentPresetNameEmpty",
    }
}

pub fn user_agent_mode_of(preferences: &Value) -> &'static str {
    if preferences
        .get("customUserAgent")
        .and_then(Value::as_str)
        .is_some_and(|value| !value.is_empty())
    {
        "custom"
    } else {
        "default"
    }
}

pub fn user_agent_preferences_with(
    preferences: &Value,
    mode: &str,
    draft: &str,
) -> Value {
    let mut merged = preferences.clone();
    if let Some(object) = merged.as_object_mut() {
        let value = if mode == "custom" && !draft.is_empty() {
            Value::String(draft.to_string())
        } else {
            Value::Null
        };
        object.insert("customUserAgent".to_string(), value);
    }
    merged
}

/// `plainSavedPresets()`: strips reactive wrappers to plain `{ name, value }` entries.
pub fn plain_saved_presets(
    presets: &[crate::apps::desktop::src::shared::browser_user_agent::BrowserUserAgentSavedPreset],
) -> Vec<Value> {
    presets
        .iter()
        .map(|preset| json!({ "name": preset.name, "value": preset.value }))
        .collect()
}

/// `patchApplied(patch, next)`: verifies the returned preferences reflect every patched field.
pub fn patch_applied(patch: &Value, next_preferences: &Value) -> bool {
    if let Some(custom_ua) = patch.get("customUserAgent") {
        if next_preferences.get("customUserAgent").unwrap_or(&Value::Null) != custom_ua {
            return false;
        }
    }
    let Some(expected_presets) = patch.get("userAgentPresets").and_then(Value::as_array) else {
        return true;
    };
    let Some(saved_presets) = next_preferences.get("userAgentPresets").and_then(Value::as_array) else {
        return false;
    };
    if saved_presets.len() != expected_presets.len() {
        return false;
    }
    expected_presets.iter().zip(saved_presets.iter()).all(|(a, b)| {
        a.get("name").and_then(Value::as_str) == b.get("name").and_then(Value::as_str)
            && a.get("value").and_then(Value::as_str) == b.get("value").and_then(Value::as_str)
    })
}

/// `patchPreferences(patch)`: applies a preferences patch through the bridge and checks parity.
pub fn patch_preferences(
    patch: &Value,
    update: &mut dyn FnMut(&Value) -> Result<Value, String>,
    on_update: &mut dyn FnMut(&Value),
) -> bool {
    let Ok(next) = update(patch) else {
        return false;
    };
    on_update(&next);
    let next_prefs = next.get("preferences").unwrap_or(&next);
    patch_applied(patch, next_prefs)
}

fn preset_label(preset: &crate::apps::desktop::src::shared::browser_user_agent::BrowserUserAgentPreset) -> String {
    if preset.platform.is_empty() {
        format!("{} {}", preset.label, preset.version)
    } else {
        format!("{} {} · {}", preset.label, preset.version, preset.platform)
    }
}

fn browser_ua_translate(locale: Locale, key: &str, params: &[(&str, String)]) -> String {
    let mut text = browser_t(locale, key);
    for (name, value) in params {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

impl Desktop {
    pub fn browser_default_user_agent(&self) -> String {
        DEFAULT_BROWSER_USER_AGENT.to_string()
    }

    pub fn browser_user_agent_settings(
        &mut self,
        th: Theme,
        data: &Value,
        cx: &mut Context<Self>,
        content: gpui_kit::Stateful<gpui_kit::Div>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let loc = self.locale();
        let prefs = data.get("local").cloned().unwrap_or_else(|| json!({}));
        if self.browser_ua_mode.is_empty() {
            self.browser_ua_mode = user_agent_mode_of(&prefs).to_string();
        }
        let default_ua = self.browser_default_user_agent();
        let draft = self.browser_ua_in.read(cx).value().to_string();
        let saved_presets = browser_user_agent_saved_presets_from(
            prefs.get("userAgentPresets").unwrap_or(&Value::Null),
        );
        let valid = is_browser_custom_user_agent(&draft);
        let error_key = browser_user_agent_error(&draft);
        let mut col = div().flex().flex_col().gap_2();
        col = col.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(th.text)
                        .child(browser_t(loc, "browser.settings.userAgent")),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .when(self.browser_ua_mode == "default", |d| {
                            let mut value = prefs.clone();
                            if let Some(object) = value.as_object_mut() {
                                object.insert("customUserAgent".to_string(), Value::Null);
                            }
                            d.child(
                                div()
                                    .id("browser-ua-mode-default")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(7.))
                                    .border(px(1.))
                                    .border_color(th.accent)
                                    .bg(th.accent_soft)
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .cursor_pointer()
                                    .child(browser_t(loc, "browser.settings.userAgentDefault"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            this.browser_ua_mode = "default".to_string();
                                            let input = this.browser_ua_in.clone();
                                            let ua = this.browser_default_user_agent();
                                            input.update(cx, |state, cx| state.set_value(&ua, _w, cx));
                                            let merged = user_agent_preferences_with(&value, "default", "");
                                            this.settings_local("browser", "browser-prefs.json", merged, cx);
                                        }),
                                    ),
                            )
                        })
                        .when(self.browser_ua_mode != "default", |d| {
                            let draft_c = draft.clone();
                            let prefs_default = prefs.clone();
                            d.child(
                                div()
                                    .id("browser-ua-mode-default-off")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(7.))
                                    .border(px(1.))
                                    .border_color(th.line)
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .cursor_pointer()
                                    .child(browser_t(loc, "browser.settings.userAgentDefault"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _ev, _w, cx| {
                                            let _ = &draft_c;
                                            this.browser_ua_mode = "default".to_string();
                                            let input = this.browser_ua_in.clone();
                                            let ua = this.browser_default_user_agent();
                                            input.update(cx, |state, cx| state.set_value(&ua, _w, cx));
                                            let merged = user_agent_preferences_with(&prefs_default, "default", "");
                                            this.settings_local("browser", "browser-prefs.json", merged, cx);
                                        }),
                                    ),
                            )
                        })
                        .when(self.browser_ua_mode == "custom", |d| {
                            d.child(
                                div()
                                    .id("browser-ua-mode-custom")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(7.))
                                    .border(px(1.))
                                    .border_color(th.accent)
                                    .bg(th.accent_soft)
                                    .text_size(px(12.))
                                    .text_color(th.text)
                                    .child(browser_t(loc, "browser.settings.userAgentCustom")),
                            )
                        })
                        .when(self.browser_ua_mode != "custom", |d| {
                            d.child(
                                div()
                                    .id("browser-ua-mode-custom-off")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(7.))
                                    .border(px(1.))
                                    .border_color(th.line)
                                    .text_size(px(12.))
                                    .text_color(th.muted)
                                    .cursor_pointer()
                                    .child(browser_t(loc, "browser.settings.userAgentCustom"))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _ev, _w, cx| {
                                            this.browser_ua_mode = "custom".to_string();
                                            let input = this.browser_ua_in.clone();
                                            let ua = this.browser_default_user_agent();
                                            input.update(cx, |state, cx| state.set_value(&ua, _w, cx));
                                            cx.notify();
                                        }),
                                    ),
                            )
                        }),
                ),
        );
        if self.browser_ua_mode == "default" {
            let copy_ua = default_ua.clone();
            col = col.child(
                div()
                    .id("browser-ua-default-value")
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(th.bg)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(th.muted)
                            .child(default_ua.clone()),
                    )
                    .child(
                        div()
                            .id("browser-ua-copy-default")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(th.accent)
                            .child(browser_t(loc, "browser.settings.userAgentCopy"))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _ev, _w, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy_ua.clone()));
                                    cx.notify();
                                }),
                            ),
                    ),
            );
            return content.child(col);
        }
        col = col.child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(if valid { th.line_strong } else { th.danger })
                .px(px(8.))
                .py(px(4.))
                .child(
                    Textarea::new(&self.browser_ua_in)
                        .appearance(false)
                        .bordered(false)
                        .w_full(),
                ),
        );
        if let Some(key) = error_key {
            let mut message = browser_t(loc, key).to_string();
            if key.contains("TooLong") {
                message = browser_ua_translate(
                    loc,
                    key,
                    &[(
                        "max",
                        BROWSER_USER_AGENT_MAX.to_string(),
                    )],
                );
            }
            col = col.child(div().text_size(px(11.)).text_color(th.danger).child(message));
        }
        let mut actions = div().flex().flex_wrap().items_center().gap_2();
        let prefs_for_reset = prefs.clone();
        actions = actions.child(
            div()
                .id("browser-ua-reset")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .border(px(1.))
                .border_color(th.line)
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.text)
                .child(browser_t(loc, "browser.settings.userAgentReset"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        this.browser_ua_mode = "default".to_string();
                        let input = this.browser_ua_in.clone();
                        let ua = this.browser_default_user_agent();
                        input.update(cx, |state, cx| state.set_value(&ua, _w, cx));
                        let merged = user_agent_preferences_with(&prefs_for_reset, "default", "");
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    }),
                ),
        );
        let prefs_for_apply = prefs.clone();
        let draft_for_apply = draft.clone();
        actions = actions.child(
            div()
                .id("browser-ua-apply")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .border(px(1.))
                .border_color(if valid { th.accent } else { th.line })
                .when(valid, |d| d.cursor_pointer())
                .when(!valid, |d| d.opacity(0.45))
                .text_size(px(12.))
                .text_color(th.text)
                .child(browser_t(loc, "browser.settings.userAgentApply"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        if !is_browser_custom_user_agent(&draft_for_apply) {
                            return;
                        }
                        let merged = user_agent_preferences_with(&prefs_for_apply, "custom", &draft_for_apply);
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    }),
                ),
        );
        col = col.child(actions);
        col = col.child(
            div()
                .text_size(px(12.))
                .text_color(th.muted)
                .child(browser_t(loc, "browser.settings.userAgentPresetBuiltIn")),
        );
        let preset_list = browser_user_agent_presets(&default_ua);
        for (index, preset) in preset_list.iter().enumerate() {
            let value = preset.value.clone();
            col = col.child(
                div()
                    .id(("browser-ua-preset-builtin", index))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(7.))
                    .border(px(1.))
                    .border_color(th.line)
                    .cursor_pointer()
                    .text_size(px(11.))
                    .text_color(th.muted)
                    .child(preset_label(preset))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _ev, _w, cx| {
                            let input = this.browser_ua_in.clone();
                            let value_c = value.clone();
                            input.update(cx, |state, cx| state.set_value(&value_c, _w, cx));
                            this.browser_ua_mode = "custom".to_string();
                            cx.notify();
                        }),
                    ),
            );
        }
        if !saved_presets.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.))
                    .text_color(th.muted)
                    .child(browser_t(loc, "browser.settings.userAgentPresetSaved")),
            );
            for (index, preset) in saved_presets.iter().enumerate() {
                let value = preset.value.clone();
                let name = preset.name.clone();
                let saved_for_delete = saved_presets.clone();
                let prefs_for_delete = prefs.clone();
                col = col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .id(("browser-ua-preset-saved", index))
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(7.))
                                .border(px(1.))
                                .border_color(th.line)
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.text)
                                .child(name.clone())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let input = this.browser_ua_in.clone();
                                        let value_c = value.clone();
                                        input.update(cx, |state, cx| state.set_value(&value_c, _w, cx));
                                        this.browser_ua_mode = "custom".to_string();
                                        cx.notify();
                                    }),
                                ),
                        )
                        .child(
                            div()
                                .id(("browser-ua-preset-delete", index))
                                .px(px(6.))
                                .py(px(4.))
                                .rounded(px(7.))
                                .border(px(1.))
                                .border_color(th.line)
                                .cursor_pointer()
                                .text_size(px(11.))
                                .text_color(th.muted)
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _ev, _w, cx| {
                                        let next: Vec<Value> = saved_for_delete
                                            .iter()
                                            .filter(|p| p.name != name)
                                            .map(|p| json!({ "name": p.name, "value": p.value }))
                                            .collect();
                                        if let Some(object) = prefs_for_delete.as_object().cloned().as_mut() {
                                            let mut merged = Value::Object(object.clone());
                                            if let Some(obj) = merged.as_object_mut() {
                                                obj.insert(
                                                    "userAgentPresets".to_string(),
                                                    Value::Array(next),
                                                );
                                            }
                                            this.settings_local("browser", "browser-prefs.json", merged, cx);
                                        }
                                    }),
                                ),
                        ),
                );
            }
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .rounded(px(8.))
                        .border(px(1.))
                        .border_color(th.line_strong)
                        .px(px(8.))
                        .py(px(4.))
                        .child(
                            Textarea::new(&self.browser_ua_preset_name_in)
                                .appearance(false)
                                .bordered(false)
                                .w_full(),
                        ),
                ),
        );
        let prefs_for_save = prefs.clone();
        let draft_for_save = draft.clone();
        col = col.child(
            div()
                .id("browser-ua-preset-save")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(7.))
                .border(px(1.))
                .border_color(th.line)
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(th.text)
                .child(browser_t(loc, "browser.settings.userAgentSavePreset"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev, _w, cx| {
                        let name = this.browser_ua_preset_name_in.read(cx).value().trim().to_string();
                        let saved = browser_user_agent_saved_presets_from(
                            prefs_for_save.get("userAgentPresets").unwrap_or(&Value::Null),
                        );
                        if let Some(error) = browser_user_agent_preset_name_error(&name, &saved) {
                            let mut message = browser_t(this.locale(), user_agent_preset_name_error_key(error));
                            if error == BrowserUserAgentPresetNameError::TooLong {
                                message = browser_ua_translate(
                                    this.locale(),
                                    user_agent_preset_name_error_key(error),
                                    &[("max", BROWSER_USER_AGENT_PRESET_NAME_MAX.to_string())],
                                );
                            } else if error == BrowserUserAgentPresetNameError::Full {
                                message = browser_ua_translate(
                                    this.locale(),
                                    user_agent_preset_name_error_key(error),
                                    &[("max", BROWSER_USER_AGENT_SAVED_PRESETS_MAX.to_string())],
                                );
                            }
                            this.settings_error = Some(message);
                            cx.notify();
                            return;
                        }
                        if !is_browser_custom_user_agent(&draft_for_save) {
                            this.settings_error = Some(browser_t(this.locale(), "browser.settings.userAgentInvalid"));
                            cx.notify();
                            return;
                        }
                        let mut next: Vec<Value> = saved
                            .iter()
                            .map(|p| json!({ "name": p.name, "value": p.value }))
                            .collect();
                        next.push(json!({ "name": name, "value": draft_for_save }));
                        let mut merged = prefs_for_save.clone();
                        if let Some(object) = merged.as_object_mut() {
                            object.insert("userAgentPresets".to_string(), Value::Array(next));
                        }
                        this.settings_error = None;
                        this.settings_local("browser", "browser-prefs.json", merged, cx);
                    }),
                ),
        );
        content.child(col)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresetMenuRect {
    pub left: f64,
    pub top: f64,
    pub bottom: f64,
    pub width: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PresetMenuStyle {
    pub left: f64,
    pub top: Option<f64>,
    pub bottom: Option<f64>,
    pub max_height: f64,
    pub flipped_up: bool,
}

pub trait BrowserUserAgentSettingsHost {
    fn copy_to_clipboard(&mut self, text: &str) -> bool;
    fn update_preferences(&mut self, patch: &Value) -> Result<Value, String>;
    fn on_snapshot_update(&mut self, snapshot: &Value);
    fn track(&mut self, event: &str, payload: Value);
    fn focus_preset_trigger(&mut self);
    fn focus_preset_item(&mut self, index: usize);
    fn focus_confirm_delete(&mut self, value: &str);
}

#[derive(Default)]
pub struct DesktopBrowserUserAgentSettingsHost {
    pub last_copied: Option<String>,
    pub last_snapshot: Option<Value>,
    pub focused: Option<String>,
}

impl BrowserUserAgentSettingsHost for DesktopBrowserUserAgentSettingsHost {
    fn copy_to_clipboard(&mut self, text: &str) -> bool {
        self.last_copied = Some(text.to_string());
        true
    }
    fn update_preferences(&mut self, patch: &Value) -> Result<Value, String> {
        Ok(patch.clone())
    }
    fn on_snapshot_update(&mut self, snapshot: &Value) {
        self.last_snapshot = Some(snapshot.clone());
    }
    fn track(&mut self, event: &str, payload: Value) {
        crate::apps::desktop::src::main::diagnostics::track::track_desktop_event(event, payload);
    }
    fn focus_preset_trigger(&mut self) { self.focused = Some("preset-trigger".to_string()); }
    fn focus_preset_item(&mut self, index: usize) { self.focused = Some(format!("preset-item:{index}")); }
    fn focus_confirm_delete(&mut self, value: &str) { self.focused = Some(format!("confirm-delete:{value}")); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserUserAgentSettingsState {
    pub default_user_agent: String,
    pub current_custom_user_agent: Option<String>,
    pub saved_presets: Vec<crate::apps::desktop::src::shared::browser_user_agent::BrowserUserAgentSavedPreset>,
    pub mode: String,
    pub draft: String,
    pub saving: bool,
    pub failed: bool,
    pub copied: bool,
    pub copied_timer_ms: Option<u64>,
    pub preset_dialog_open: bool,
    pub preset_name: String,
    pub preset_name_touched: bool,
    pub preset_save_failed: bool,
    pub preset_delete_failed: bool,
    pub pending_delete: Option<String>,
    pub preset_menu_open: bool,
    pub preset_trigger_id: Option<String>,
    pub preset_menu_style: PresetMenuStyle,
    pub focused_preset_index: usize,
    pub listeners_attached: bool,
}

impl Default for BrowserUserAgentSettingsState {
    fn default() -> Self {
        Self {
            default_user_agent: DEFAULT_BROWSER_USER_AGENT.to_string(),
            current_custom_user_agent: None,
            saved_presets: Vec::new(),
            mode: "default".to_string(),
            draft: DEFAULT_BROWSER_USER_AGENT.to_string(),
            saving: false,
            failed: false,
            copied: false,
            copied_timer_ms: None,
            preset_dialog_open: false,
            preset_name: String::new(),
            preset_name_touched: false,
            preset_save_failed: false,
            preset_delete_failed: false,
            pending_delete: None,
            preset_menu_open: false,
            preset_trigger_id: None,
            preset_menu_style: PresetMenuStyle::default(),
            focused_preset_index: 0,
            listeners_attached: false,
        }
    }
}

impl BrowserUserAgentSettingsState {
    fn apply_patch_via_host(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, patch: &Value) -> bool {
        self.saving = true;
        let ok = match host.update_preferences(patch) {
            Ok(next) => {
                host.on_snapshot_update(&next);
                let next_prefs = next.get("preferences").unwrap_or(&next);
                patch_applied(patch, next_prefs)
            }
            Err(_) => false,
        };
        self.saving = false;
        ok
    }

    /// 1. `update`
    pub fn update(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, custom_user_agent: Option<&str>) {
        self.failed = false;
        let patch = json!({ "customUserAgent": custom_user_agent });
        let ok = self.apply_patch_via_host(host, &patch);
        self.failed = !ok;
        if ok {
            self.current_custom_user_agent = custom_user_agent.map(str::to_string);
            host.track(
                "settings_changed",
                json!({
                    "key": "browser-user-agent",
                    "value": if custom_user_agent.is_none() { "default" } else { "custom" },
                    "source_panel": "settings",
                }),
            );
        }
    }

    /// 2. `setMode`
    pub fn set_mode(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, value: &str) {
        if value == "custom" {
            self.mode = "custom".to_string();
            if self.current_custom_user_agent.is_none() {
                self.draft = self.default_user_agent.clone();
            }
        } else if value == "default" {
            self.reset_to_default(host);
        }
    }

    /// 3. `resetToDefault`
    pub fn reset_to_default(&mut self, host: &mut dyn BrowserUserAgentSettingsHost) {
        let previous_draft = self.draft.clone();
        self.mode = "default".to_string();
        self.draft = self.default_user_agent.clone();
        if self.current_custom_user_agent.is_none() {
            return;
        }
        self.update(host, None);
        if self.failed && self.current_custom_user_agent.is_some() {
            self.mode = "custom".to_string();
            self.draft = previous_draft;
        }
    }

    /// 4. `applyPreset`
    pub fn apply_preset(&mut self, value: &str) {
        let (kind, key) = value.split_once(':').unwrap_or((value, ""));
        let found = if kind == "builtin" {
            browser_user_agent_presets(&self.default_user_agent)
                .into_iter()
                .find(|entry| entry.id == key)
                .map(|entry| entry.value)
        } else {
            key.parse::<usize>()
                .ok()
                .and_then(|idx| self.saved_presets.get(idx))
                .map(|entry| entry.value.clone())
        };
        self.pending_delete = None;
        if let Some(ua) = found {
            self.draft = ua;
        }
    }

    /// 5. `save`
    pub fn save(&mut self, host: &mut dyn BrowserUserAgentSettingsHost) {
        let valid = is_browser_custom_user_agent(&self.draft);
        let dirty = self.current_custom_user_agent.as_deref() != Some(self.draft.as_str());
        if valid && dirty {
            let value = self.draft.clone();
            self.update(host, Some(&value));
        }
    }

    /// 6. `copyDefault`
    pub fn copy_default(&mut self, host: &mut dyn BrowserUserAgentSettingsHost) -> bool {
        if !host.copy_to_clipboard(&self.default_user_agent) {
            return false;
        }
        self.copied = true;
        self.copied_timer_ms = Some(1500);
        true
    }

    /// 7. `openPresetDialog`
    pub fn open_preset_dialog(&mut self) {
        self.preset_name.clear();
        self.preset_name_touched = false;
        self.preset_save_failed = false;
        self.preset_dialog_open = true;
    }

    /// 8. `savePreset`
    pub fn save_preset(&mut self, host: &mut dyn BrowserUserAgentSettingsHost) -> bool {
        self.preset_name_touched = true;
        self.preset_save_failed = false;
        if browser_user_agent_preset_name_error(&self.preset_name, &self.saved_presets).is_some()
            || !is_browser_custom_user_agent(&self.draft)
        {
            return false;
        }
        let mut next = plain_saved_presets(&self.saved_presets);
        let entry_name = self.preset_name.trim().to_string();
        let entry_value = self.draft.clone();
        next.push(json!({ "name": entry_name, "value": entry_value }));
        if self.apply_patch_via_host(host, &json!({ "userAgentPresets": next })) {
            self.saved_presets.push(
                crate::apps::desktop::src::shared::browser_user_agent::BrowserUserAgentSavedPreset {
                    name: entry_name,
                    value: entry_value,
                },
            );
            self.preset_dialog_open = false;
            host.track(
                "settings_changed",
                json!({
                    "key": "browser-user-agent-presets",
                    "value": "added",
                    "source_panel": "settings",
                }),
            );
            true
        } else {
            self.preset_save_failed = true;
            false
        }
    }

    /// 9. `presetTrigger`
    pub fn preset_trigger(&self) -> Option<&str> {
        self.preset_trigger_id.as_deref()
    }

    /// 10. `presetItems`
    pub fn preset_items(&self) -> Vec<(String, String)> {
        let mut items: Vec<(String, String)> = browser_user_agent_presets(&self.default_user_agent)
            .into_iter()
            .map(|preset| (format!("builtin:{}", preset.id), preset_label(&preset)))
            .collect();
        for (index, preset) in self.saved_presets.iter().enumerate() {
            items.push((format!("saved:{index}"), preset.name.clone()));
        }
        items
    }

    /// 11. `focusPresetItem`
    pub fn focus_preset_item(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, index: isize) {
        let len = self.preset_items().len();
        if len == 0 {
            self.focused_preset_index = 0;
            return;
        }
        let clamped = index.clamp(0, (len - 1) as isize) as usize;
        self.focused_preset_index = clamped;
        host.focus_preset_item(clamped);
    }

    /// 12. `openPresetMenu`
    pub fn open_preset_menu(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, focus_last: bool) {
        let len = self.preset_items().len();
        let target = if focus_last { len.saturating_sub(1) } else { 0 } as isize;
        if self.preset_menu_open {
            self.focus_preset_item(host, target);
            return;
        }
        if self.saving {
            return;
        }
        self.pending_delete = None;
        self.preset_menu_open = true;
        self.listeners_attached = true;
        self.focus_preset_item(host, target);
    }

    /// 13. `closePresetMenu`
    pub fn close_preset_menu(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, refocus: bool) {
        if !self.preset_menu_open {
            return;
        }
        self.preset_menu_open = false;
        self.pending_delete = None;
        self.listeners_attached = false;
        if refocus {
            host.focus_preset_trigger();
        }
    }

    /// 14. `togglePresetMenu`
    pub fn toggle_preset_menu(&mut self, host: &mut dyn BrowserUserAgentSettingsHost) {
        if self.preset_menu_open {
            self.close_preset_menu(host, false);
        } else {
            self.open_preset_menu(host, false);
        }
    }

    /// 15. `positionPresetMenu`
    pub fn position_preset_menu(
        &mut self,
        trigger: PresetMenuRect,
        surface_width: f64,
        surface_height: f64,
        viewport_width: f64,
        viewport_height: f64,
        edge: f64,
        gap: f64,
    ) -> PresetMenuStyle {
        let below = viewport_height - edge - trigger.bottom - gap;
        let above = trigger.top - gap - edge;
        let flip_up = below < surface_height && above > below;
        let left = trigger.left.min(viewport_width - edge - surface_width).max(edge);
        let style = if flip_up {
            PresetMenuStyle {
                left,
                top: None,
                bottom: Some(viewport_height - trigger.top + gap),
                max_height: above.max(0.0),
                flipped_up: true,
            }
        } else {
            PresetMenuStyle {
                left,
                top: Some(trigger.bottom + gap),
                bottom: None,
                max_height: below.max(0.0),
                flipped_up: false,
            }
        };
        self.preset_menu_style = style.clone();
        style
    }

    /// 16. `onPresetPointerDown`
    pub fn on_preset_pointer_down(
        &mut self,
        host: &mut dyn BrowserUserAgentSettingsHost,
        inside_menu: bool,
        inside_trigger: bool,
    ) {
        if inside_menu || inside_trigger {
            return;
        }
        self.close_preset_menu(host, false);
    }

    /// 17. `onPresetEscape`
    pub fn on_preset_escape(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, key: &str) -> bool {
        if key != "Escape" {
            return false;
        }
        self.close_preset_menu(host, true);
        true
    }

    /// 18. `onPresetMenuKeydown`
    pub fn on_preset_menu_keydown(
        &mut self,
        host: &mut dyn BrowserUserAgentSettingsHost,
        key: &str,
        shift_key: bool,
        active_is_item: bool,
        has_row_action: bool,
    ) -> bool {
        let len = self.preset_items().len();
        if key == "Tab" {
            if active_is_item && !shift_key && has_row_action {
                return true;
            }
            if !active_is_item && shift_key {
                let idx = self.focused_preset_index as isize;
                self.focus_preset_item(host, idx);
                return true;
            }
            self.close_preset_menu(host, true);
            return true;
        }
        if len == 0 {
            return false;
        }
        let next = match key {
            "ArrowDown" => Some((self.focused_preset_index + 1) % len),
            "ArrowUp" => Some((self.focused_preset_index + len - 1) % len),
            "Home" => Some(0),
            "End" => Some(len - 1),
            _ => None,
        };
        if let Some(target) = next {
            self.focus_preset_item(host, target as isize);
            return true;
        }
        false
    }

    /// 19. `choosePreset`
    pub fn choose_preset(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, value: &str) {
        self.apply_preset(value);
        self.close_preset_menu(host, true);
    }

    /// 20. `requestDelete`
    pub fn request_delete(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, value: &str) {
        self.pending_delete = Some(value.to_string());
        self.preset_delete_failed = false;
        host.focus_confirm_delete(value);
    }

    /// 21. `deletePreset`
    pub fn delete_preset(&mut self, host: &mut dyn BrowserUserAgentSettingsHost, value: &str) -> bool {
        let index = match value.strip_prefix("saved:").and_then(|s| s.parse::<usize>().ok()) {
            Some(i) => i,
            None => return false,
        };
        let builtin_len = browser_user_agent_presets(&self.default_user_agent).len();
        let position = (builtin_len + index) as isize;
        self.pending_delete = None;
        let next_presets: Vec<Value> = self
            .saved_presets
            .iter()
            .enumerate()
            .filter(|(entry_idx, _)| *entry_idx != index)
            .map(|(_, p)| json!({ "name": p.name, "value": p.value }))
            .collect();
        let ok = self.apply_patch_via_host(host, &json!({ "userAgentPresets": next_presets }));
        self.preset_delete_failed = !ok;
        if ok {
            if index < self.saved_presets.len() {
                self.saved_presets.remove(index);
            }
            host.track(
                "settings_changed",
                json!({
                    "key": "browser-user-agent-presets",
                    "value": "removed",
                    "source_panel": "settings",
                }),
            );
        }
        if self.preset_menu_open {
            self.focus_preset_item(host, position);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::desktop::src::shared::browser_user_agent::BrowserUserAgentSavedPreset;

    #[core::prelude::v1::test]
    fn validates_custom_user_agents() {
        assert!(browser_user_agent_error("Mozilla/5.0 (X11; Linux x86_64)").is_none());
        assert_eq!(browser_user_agent_error(""), Some("browser.settings.userAgentInvalid"));
        assert_eq!(browser_user_agent_error("a\nb"), Some("browser.settings.userAgentNewline"));
        assert_eq!(browser_user_agent_error(&"a".repeat(513)), Some("browser.settings.userAgentTooLong"));
    }

    #[core::prelude::v1::test]
    fn reports_preset_name_errors_and_updates_preferences() {
        let saved = vec![BrowserUserAgentSavedPreset { name: "Dev".into(), value: "UA".into() }];
        assert_eq!(
            browser_user_agent_preset_name_error("dev", &saved),
            Some(BrowserUserAgentPresetNameError::Duplicate)
        );
        assert_eq!(
            browser_user_agent_preset_name_error("", &saved),
            Some(BrowserUserAgentPresetNameError::Empty)
        );
        assert_eq!(user_agent_mode_of(&json!({"customUserAgent": null})), "default");
        assert_eq!(user_agent_mode_of(&json!({"customUserAgent": "UA"})), "custom");
        let merged = user_agent_preferences_with(&json!({"a": 1}), "custom", "UA");
        assert_eq!(merged["customUserAgent"], json!("UA"));
        let cleared = user_agent_preferences_with(&merged, "default", "UA");
        assert_eq!(cleared["customUserAgent"], Value::Null);
    }
}
