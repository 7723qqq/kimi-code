//! Port of `apps/desktop/src/shared/track-events.ts` (740 lines).
//!
//! The TS module is one zod `discriminatedUnion('event', ...)` schema over the
//! renderer telemetry events: 66 variants, each an object `{ event, properties }`
//! whose `properties` is itself a (sometimes nested) discriminated union or a
//! plain object schema.
//!
//! This port keeps the same accept/reject behavior and the same field
//! normalization. `parse_renderer_track_event` is `rendererTrackEventSchema.parse`
//! (see `renderer_track_event_schema`): it takes a `{ event, properties }` JSON
//! value and returns the parsed payload with the same transform/`.catch`
//! semantics as zod:
//!
//! - unknown object keys are stripped (zod's default object mode);
//! - `z.enum` / `z.literal` reject unknown strings;
//! - `clampedCountSchema` / `clampedPerfMsSchema` reject negative or fractional
//!   numbers and clamp at 1_000_000 / 86_400_000;
//! - `optionalCappedStringSchema`, `optionalBooleanSchema`,
//!   `optionalDurationSchema` and the other `.optional().catch(undefined)`
//!   fields fall back to `None` when present-but-invalid, and stay `None` when
//!   absent;
//! - required invalid fields fail the whole event, exactly like `safeParse`.
//!
//! `string().max(64)` is measured in UTF-16 code units, like zod counts them.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use crate::apps::desktop::src::shared::action_ids::{ACTION_INVOKED_IDS, SHORTCUT_ACTION_IDS};

pub const TS_SOURCE: &str = "apps/desktop/src/shared/track-events.ts";
pub const TS_LINES: usize = 740;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("rendererTrackEventSchema", "const"),
    ("RendererTrackEvent", "type"),
    ("RendererEventName", "type"),
    ("RendererEventPayloads", "type"),
    ("ActionInvokedEvent", "type"),
    ("UpdatePromptShownEvent", "type"),
    ("UpdatePromptActionEvent", "type"),
    ("OccupiedPromptShownEvent", "type"),
    ("OccupiedChoiceEvent", "type"),
    ("SessionStaleShownEvent", "type"),
    ("OnboardingStepEvent", "type"),
    ("OauthLoginStepEvent", "type"),
    ("ShortcutBindingChangedEvent", "type"),
    ("SettingsChangedEvent", "type"),
    ("NativeFeatureUsedEvent", "type"),
    ("ApprovalDecisionEvent", "type"),
    ("ApprovalDecisionName", "type"),
    ("SessionMenuActionEvent", "type"),
    ("SessionReloadResultEvent", "type"),
    ("SessionEmojiChangedEvent", "type"),
    ("AttachmentAddedEvent", "type"),
    ("UiElementToggledEvent", "type"),
    ("SessionCreatedEvent", "type"),
    ("SessionCreatedSource", "type"),
    ("NotificationKindEvent", "type"),
    ("OnboardingCompletedEvent", "type"),
    ("OnboardingAbandonedEvent", "type"),
    ("SearchExecutedEvent", "type"),
    ("IdentitySwitchEvent", "type"),
    ("PlanUsageCardViewedEvent", "type"),
    ("TelemetryConsentChangedEvent", "type"),
    ("RendererErrorEvent", "type"),
    ("ConnectionRestoredEvent", "type"),
    ("WorkspaceCountEvent", "type"),
    ("WorkspaceCreatedEvent", "type"),
    ("WorkspaceDirChangedEvent", "type"),
    ("WorkspaceRemovedEvent", "type"),
    ("RemoteControlActionEvent", "type"),
    ("SessionBusyLongtasksEvent", "type"),
    ("SessionOpenTimingEvent", "type"),
];

// ---------------------------------------------------------------------------
// Shared limits (the top-level zod schemas)
// ---------------------------------------------------------------------------

pub const SHORT_STRING_MAX: usize = 64;
pub const CLAMPED_COUNT_MAX: f64 = 1_000_000.0;
pub const CLAMPED_PERF_MS_MAX: f64 = 86_400_000.0;
pub const OPTIONAL_DURATION_MAX: f64 = 3_600_000.0;

// ---------------------------------------------------------------------------
// Enum members (protocol data: exact TS strings)
// ---------------------------------------------------------------------------

pub const CHANNEL_VALUES: &[&str] = &["latest", "canary", "stable"];
pub const SETTINGS_SOURCE_PANEL_VALUES: &[&str] =
    &["settings", "mobile_settings", "update_prompt", "user_menu"];
pub const SHORTCUT_BINDING_OP_VALUES: &[&str] = &["assign", "reset", "clear"];
pub const FONT_MODE_VALUES: &[&str] = &["same", "system", "kimi", "custom"];
pub const WORKTREE_AVAILABILITY_VALUES: &[&str] =
    &["available", "loading", "not_git_repo", "remote_host", "check_failed"];
pub const WORKTREE_UNAVAILABLE_REASON_VALUES: &[&str] = &[
    "loading",
    "remote_host",
    "not_git_repo",
    "repo_subdirectory",
    "invalid_git_metadata",
    "empty_repo",
    "git_unavailable",
    "git_check_failed",
    "repo_check_failed",
    "request_failed",
];
pub const SETTINGS_CHANGED_KEYS: &[&str] = &[
    "language",
    "theme",
    "font-size",
    "vibrancy",
    "prevent-system-sleep",
    "prevent-lid-sleep",
    "notifications",
    "open-in-default",
    "dock-icon",
    "sidebar-multi-tab",
    "session-mentions",
    "context-inspector",
    "beta-features",
    "notify-user",
    "prompt-prediction",
    "tower",
    "wait-for",
    "native-title-bar",
    "update-auto-download",
    "browser-autoplay",
    "browser-sound",
    "browser-agent-control",
    "browser-subagent-control",
    "browser-search-engine",
    "browser-ask-where-to-save",
    "browser-agent-download-location",
    "browser-agent-download-limit",
    "browser-default-zoom",
    "browser-user-agent",
    "browser-user-agent-presets",
    "font-ui",
    "font-transcript",
    "font-code",
    "font-terminal",
    "font-terminal-size",
    "running-send-mode",
    "browser-tab-title",
];
pub const RENDERER_EVENT_NAMES: &[&str] = &[
    "action_invoked",
    "update_prompt_shown",
    "update_prompt_action",
    "cli_session_import_notice_shown",
    "cli_session_import_notice_action",
    "cli_session_import_dialog_opened",
    "cli_session_import_completed",
    "desktop_announcement",
    "forced_upgrade_prompt_shown",
    "forced_upgrade_action",
    "forced_upgrade_state_changed",
    "occupied_prompt_shown",
    "occupied_choice",
    "session_stale_shown",
    "onboarding_step",
    "onboarding_completed",
    "onboarding_abandoned",
    "oauth_login_step",
    "shortcut_binding_changed",
    "settings_changed",
    "native_feature_used",
    "approval_decision",
    "session_menu_action",
    "session_reload_result",
    "session_emoji_changed",
    "attachment_added",
    "ui_element_toggled",
    "session_created",
    "worktree_remove_finished",
    "worktree_entry_selected",
    "worktree_entry_selector_opened",
    "worktree_manage_viewed",
    "worktree_artifact_opened",
    "notification_shown",
    "notification_clicked",
    "search_opened",
    "search_executed",
    "logout",
    "identity_switch",
    "plan_usage_card_viewed",
    "upgrade_clicked",
    "telemetry_consent_changed",
    "renderer_error",
    "connection_lost",
    "connection_restored",
    "workspace_added",
    "workspace_created",
    "workspace_dir_added",
    "workspace_dir_removed",
    "workspace_removed",
    "file_tree_root_switched",
    "remote_control_action",
    "session_busy_longtasks",
    "session_open_timing",
    "prediction_shown",
    "prediction_accepted",
    "prediction_submitted",
    "feedback_submit_result",
    "feedback_attachment_upload",
    "global_feedback_dialog",
    "reply_feedback_action",
    "reply_feedback_popover_closed",
    "webbridge_guide_show",
    "webbridge_guide_click",
    "webbridge_connect_result",
    "cu_permission_click",
    "cu_permission_result",
];

// ---------------------------------------------------------------------------
// Type aliases (the decoded payloads are JSON objects)
// ---------------------------------------------------------------------------

pub type RendererTrackEvent = Value;
pub type RendererEventName = String;
pub type RendererEventPayloads = Value;
pub type ActionInvokedEvent = Value;
pub type UpdatePromptShownEvent = Value;
pub type UpdatePromptActionEvent = Value;
pub type OccupiedPromptShownEvent = Value;
pub type OccupiedChoiceEvent = Value;
pub type SessionStaleShownEvent = Value;
pub type OnboardingStepEvent = Value;
pub type OauthLoginStepEvent = Value;
pub type ShortcutBindingChangedEvent = Value;
pub type SettingsChangedEvent = Value;
pub type NativeFeatureUsedEvent = Value;
pub type ApprovalDecisionEvent = Value;
pub type ApprovalDecisionName = String;
pub type SessionMenuActionEvent = Value;
pub type SessionReloadResultEvent = Value;
pub type SessionEmojiChangedEvent = Value;
pub type AttachmentAddedEvent = Value;
pub type UiElementToggledEvent = Value;
pub type SessionCreatedEvent = Value;
pub type SessionCreatedSource = String;
pub type NotificationKindEvent = Value;
pub type OnboardingCompletedEvent = Value;
pub type OnboardingAbandonedEvent = Value;
pub type SearchExecutedEvent = Value;
pub type IdentitySwitchEvent = Value;
pub type PlanUsageCardViewedEvent = Value;
pub type TelemetryConsentChangedEvent = Value;
pub type RendererErrorEvent = Value;
pub type ConnectionRestoredEvent = Value;
pub type WorkspaceCountEvent = Value;
pub type WorkspaceCreatedEvent = Value;
pub type WorkspaceDirChangedEvent = Value;
pub type WorkspaceRemovedEvent = Value;
pub type RemoteControlActionEvent = Value;
pub type SessionBusyLongtasksEvent = Value;
pub type SessionOpenTimingEvent = Value;

// ---------------------------------------------------------------------------
// Schema primitives
//
// Each field rule returns `Some(decoded)` or `None` for an invalid input. The
// field combinators decide what an invalid input means (reject the object, or
// `.catch(undefined)` it) exactly like the zod wrapper they mirror.
// ---------------------------------------------------------------------------

/// UTF-16 code-unit length, how JavaScript (and so zod's `.max`) measures a string.
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `z.enum(values)`.
pub fn enum_value(value: &Value, values: &[&str]) -> Option<String> {
    let text = value.as_str()?;
    values.contains(&text).then(|| text.to_string())
}

/// `z.literal(expected)`.
pub fn literal_value(value: &Value, expected: &str) -> Option<String> {
    (value.as_str()? == expected).then(|| expected.to_string())
}

/// `shortStringSchema` = `z.string().min(1).max(64)`.
pub fn short_string(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let units = utf16_len(text);
    (1..=SHORT_STRING_MAX).contains(&units).then(|| text.to_string())
}

/// `optionalCappedStringSchema` = `z.string().max(64)` (the `.optional().catch`
/// is applied by the field combinator).
pub fn capped_string(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (utf16_len(text) <= SHORT_STRING_MAX).then(|| text.to_string())
}

/// `z.number().int()`: an integral JSON number (JS doubles: `1.0` is integral).
pub fn int_number(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    number.is_finite().then_some(number).filter(|n| n.fract() == 0.0)
}

/// `z.number().int().nonnegative()`.
pub fn non_negative_int(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| *n >= 0.0)
}

/// `clampedCountSchema`: nonnegative int transformed with `Math.min(v, 1_000_000)`.
pub fn clamped_count(value: &Value) -> Option<f64> {
    non_negative_int(value).map(|n| n.min(CLAMPED_COUNT_MAX))
}

/// `clampedPerfMsSchema`: nonnegative int transformed with `Math.min(v, 86_400_000)`.
pub fn clamped_perf_ms(value: &Value) -> Option<f64> {
    non_negative_int(value).map(|n| n.min(CLAMPED_PERF_MS_MAX))
}

/// `z.number().int().nonnegative().max(3_600_000)`.
pub fn optional_duration(value: &Value) -> Option<f64> {
    non_negative_int(value).filter(|n| *n <= OPTIONAL_DURATION_MAX)
}

/// `z.number().int().nonnegative().max(86_400_000)`.
pub fn capped_day_ms(value: &Value) -> Option<f64> {
    non_negative_int(value).filter(|n| *n <= CLAMPED_PERF_MS_MAX)
}

/// `z.number().int().nonnegative().max(1000)`.
pub fn capped_workspace_count(value: &Value) -> Option<f64> {
    non_negative_int(value).filter(|n| *n <= 1000.0)
}

/// `z.number().int().min(1).max(64)`.
pub fn roots_count(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| (1.0..=64.0).contains(n))
}

/// `z.number().int().min(1).max(100)`.
pub fn attachment_count(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| (1.0..=100.0).contains(n))
}

/// `z.number().int().min(1)` (`total_steps`).
pub fn positive_int(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| *n >= 1.0)
}

/// `z.number().int().min(100).max(599)` (`http_status`).
pub fn http_status(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| (100.0..=599.0).contains(n))
}

/// `z.number().int().positive()`.
pub fn positive_int_id(value: &Value) -> Option<f64> {
    int_number(value).filter(|n| *n > 0.0)
}

/// `z.number().int().nonnegative().max(Number.MAX_SAFE_INTEGER)`.
pub fn safe_non_negative_int(value: &Value) -> Option<f64> {
    non_negative_int(value).filter(|n| *n <= 9_007_199_254_740_991.0)
}

/// `z.string().max(128)` (`enterprise_id`).
pub fn capped_128_string(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (utf16_len(text) <= 128).then(|| text.to_string())
}

/// `z.literal(1)` (`sample_rate`).
pub fn literal_one(value: &Value) -> Option<f64> {
    value.as_f64().filter(|n| *n == 1.0)
}

/// `/^(9|[12]\d|3[0-2])$/` over `font-terminal-size` custom values.
pub fn is_terminal_font_size(text: &str) -> bool {
    let bytes = text.as_bytes();
    match bytes {
        [b'9'] => true,
        [tens, ones] => {
            (*tens == b'1' || *tens == b'2') && ones.is_ascii_digit()
                || *tens == b'3' && (b'0'..=b'2').contains(ones)
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Field combinators
// ---------------------------------------------------------------------------

/// `z.enum(values).optional().catch(undefined)` / any `.optional().catch(undefined)`:
/// absent or invalid is `None`, valid is kept.
fn caught<T>(object: &serde_json::Map<String, Value>, key: &str, rule: impl Fn(&Value) -> Option<T>) -> Option<T> {
    object.get(key).and_then(rule)
}

/// `z.<schema>().optional()` without `.catch`: absent is `None`, present-but-invalid rejects.
fn optional_strict<T>(
    object: &serde_json::Map<String, Value>,
    key: &str,
    rule: impl Fn(&Value) -> Option<T>,
) -> Option<Option<T>> {
    match object.get(key) {
        None => Some(None),
        Some(value) => rule(value).map(Some),
    }
}

/// `z.boolean()`.
fn boolean_value(value: &Value) -> Option<bool> {
    value.as_bool()
}

/// `z.number().int()` (any sign).
fn any_int(value: &Value) -> Option<f64> {
    int_number(value)
}

/// `z.number().int().nonnegative()`.
fn any_non_negative_int(value: &Value) -> Option<f64> {
    non_negative_int(value)
}

fn object_of(value: &Value) -> Option<&serde_json::Map<String, Value>> {
    value.as_object()
}

fn insert(out: &mut serde_json::Map<String, Value>, key: &str, value: Value) {
    out.insert(key.to_string(), value);
}

fn insert_opt(out: &mut serde_json::Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        insert(out, key, value);
    }
}

/// JS numbers are doubles, but integral values print without a decimal point
/// and compare equal to integer JSON numbers, so integral values are stored as
/// integer `serde_json` numbers.
fn number_value(value: f64) -> Value {
    let number = if value.fract() == 0.0 && value >= -9_223_372_036_854_775_808.0 && value < 9_223_372_036_854_775_808.0 {
        #[allow(clippy::cast_possible_truncation)]
        serde_json::Number::from(value as i64)
    } else {
        match serde_json::Number::from_f64(value) {
            Some(number) => number,
            None => return Value::Null,
        }
    };
    Value::Number(number)
}

fn string_value(value: &str) -> Value {
    Value::String(value.to_string())
}

// ---------------------------------------------------------------------------
// Reusable property schemas
// ---------------------------------------------------------------------------

/// `settingsSourcePanel` spread: `source_panel` optional enum, caught.
fn source_panel(object: &serde_json::Map<String, Value>, out: &mut serde_json::Map<String, Value>) {
    insert_opt(
        out,
        "source_panel",
        caught(object, "source_panel", |v| enum_value(v, SETTINGS_SOURCE_PANEL_VALUES)).map(Value::String),
    );
}

/// `forcedUpgradeProperties`.
fn forced_upgrade_properties(object: &serde_json::Map<String, Value>) -> Option<serde_json::Map<String, Value>> {
    let client = literal_value(object.get("client")?, "desktop")?;
    let current_version = short_string(object.get("current_version")?)?;
    let minimum_version = short_string(object.get("minimum_version")?)?;
    let target_version = caught(object, "target_version", capped_string);
    let channel = enum_value(object.get("channel")?, CHANNEL_VALUES)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "client", string_value(&client));
    insert(&mut out, "current_version", string_value(&current_version));
    insert(&mut out, "minimum_version", string_value(&minimum_version));
    insert_opt(&mut out, "target_version", target_version.map(|v| string_value(&v)));
    insert(&mut out, "channel", string_value(&channel));
    Some(out)
}

/// `feedbackClientErrorProperties` spread.
fn feedback_client_error_properties(
    object: &serde_json::Map<String, Value>,
    out: &mut serde_json::Map<String, Value>,
) {
    insert_opt(out, "error_class", caught(object, "error_class", capped_string).map(|v| string_value(&v)));
    insert_opt(out, "error_code", caught(object, "error_code", capped_string).map(|v| string_value(&v)));
    insert_opt(out, "http_status", caught(object, "http_status", http_status).map(number_value));
}

// ---------------------------------------------------------------------------
// Nested discriminated unions
// ---------------------------------------------------------------------------

/// `shortcutBindingChangedPropertiesSchema`.
pub fn parse_shortcut_binding_changed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let op = object.get("op").and_then(Value::as_str)?;
    match op {
        "assign" | "reset" | "clear" => {
            let action = enum_value(object.get("action")?, SHORTCUT_ACTION_IDS)?;
            let mut out = serde_json::Map::new();
            insert(&mut out, "action", string_value(&action));
            insert(&mut out, "op", string_value(op));
            insert_opt(&mut out, "had_conflict", caught(object, "had_conflict", boolean_value).map(Value::Bool));
            Some(Value::Object(out))
        }
        "reset_all" => {
            let action = literal_value(object.get("action")?, "*")?;
            let mut out = serde_json::Map::new();
            insert(&mut out, "action", string_value(&action));
            insert(&mut out, "op", string_value(op));
            insert_opt(&mut out, "had_conflict", caught(object, "had_conflict", boolean_value).map(Value::Bool));
            Some(Value::Object(out))
        }
        _ => None,
    }
}

/// The `value` schema per `settingsChangedPropertiesSchema` discriminator.
fn settings_changed_value(key: &str, value: &Value) -> Option<Value> {
    let enum_string = |values: &[&str]| enum_value(value, values).map(|v| string_value(&v));
    match key {
        "language" => enum_string(&["en", "zh"]),
        "theme" => enum_string(&["system", "light", "dark"]),
        "font-size" => enum_string(&["small", "medium", "large", "xlarge"]),
        "vibrancy" => enum_string(&["on", "off"]),
        "prevent-system-sleep" => {
            enum_string(&["allow-sleep", "prevent-app-suspension", "prevent-display-sleep"])
        }
        "prevent-lid-sleep" => enum_string(&["on", "off"]),
        "notifications" => enum_string(&["on", "off"]),
        "open-in-default" => short_string(value).map(|v| string_value(&v)),
        "dock-icon" => enum_string(&["light", "dark"]),
        "sidebar-multi-tab"
        | "session-mentions"
        | "context-inspector"
        | "beta-features"
        | "notify-user"
        | "prompt-prediction"
        | "tower"
        | "wait-for"
        | "native-title-bar"
        | "update-auto-download"
        | "browser-agent-control"
        | "browser-subagent-control"
        | "browser-ask-where-to-save" => enum_string(&["on", "off"]),
        "browser-autoplay" => enum_string(&["allow", "block"]),
        "browser-sound" => enum_string(&["on", "muted"]),
        "browser-search-engine" => enum_string(&["google", "bing", "duckduckgo", "baidu"]),
        "browser-agent-download-location" => enum_string(&["default", "custom"]),
        "browser-agent-download-limit" => enum_string(&["100mb", "500mb", "1gb", "5gb", "unlimited"]),
        "browser-default-zoom" => enum_string(&["75", "90", "100", "110", "125", "150"]),
        "browser-user-agent" => enum_string(&["default", "custom"]),
        "browser-user-agent-presets" => enum_string(&["added", "removed"]),
        "font-ui" | "font-transcript" | "font-code" | "font-terminal" => {
            enum_value(value, FONT_MODE_VALUES).map(|v| string_value(&v))
        }
        "font-terminal-size" => {
            let text = value.as_str()?;
            if text == "default" || is_terminal_font_size(text) {
                Some(string_value(text))
            } else {
                None
            }
        }
        "running-send-mode" => enum_string(&["steer", "queue"]),
        "browser-tab-title" => {
            enum_string(&["workspace-session", "session-workspace", "workspace", "session", "none"])
        }
        _ => None,
    }
}

/// `settingsChangedPropertiesSchema`.
pub fn parse_settings_changed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let key = object.get("key")?.as_str()?;
    if !SETTINGS_CHANGED_KEYS.contains(&key) {
        return None;
    }
    let decoded = settings_changed_value(key, object.get("value")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "key", string_value(key));
    insert(&mut out, "value", decoded);
    source_panel(object, &mut out);
    Some(Value::Object(out))
}

/// `remote_control_action` properties: `z.discriminatedUnion('action', ...)`.
pub fn parse_remote_control_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = object.get("action")?.as_str()?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(action));
    match action {
        "enable" => {
            let outcome = enum_value(object.get("outcome")?, &["ok", "error", "conflict", "login_required"])?;
            insert(&mut out, "outcome", string_value(&outcome));
        }
        "disable" => {
            let outcome = enum_value(object.get("outcome")?, &["ok", "error"])?;
            insert(&mut out, "outcome", string_value(&outcome));
        }
        "takeover" | "rename" => {
            let outcome = enum_value(object.get("outcome")?, &["ok", "error", "cancelled"])?;
            insert(&mut out, "outcome", string_value(&outcome));
        }
        "copy_link" => {
            let source = enum_value(object.get("source")?, &["panel", "conflict_dialog"])?;
            let outcome = enum_value(object.get("outcome")?, &["ok", "error"])?;
            insert(&mut out, "source", string_value(&source));
            insert(&mut out, "outcome", string_value(&outcome));
        }
        "open_link" => {
            let source = enum_value(object.get("source")?, &["panel", "conflict_dialog"])?;
            insert(&mut out, "source", string_value(&source));
        }
        "refresh_devices" => {}
        "deactivate" | "delete" => {
            let outcome = enum_value(object.get("outcome")?, &["ok", "error", "cancelled"])?;
            let target = enum_value(object.get("target")?, &["current_device", "other_device"])?;
            insert(&mut out, "outcome", string_value(&outcome));
            insert(&mut out, "target", string_value(&target));
        }
        _ => return None,
    }
    Some(Value::Object(out))
}

/// `global_feedback_dialog` properties: `z.discriminatedUnion('action', ...)`.
pub fn parse_global_feedback_dialog_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = object.get("action")?.as_str()?;
    const SOURCES: &[&str] = &["user_menu", "sidebar", "command", "menu"];
    const HOST_KINDS: &[&str] = &["local", "ssh", "none"];
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(action));
    match action {
        "blocked" => {
            let source = enum_value(object.get("source")?, SOURCES)?;
            let host_kind = enum_value(object.get("host_kind")?, HOST_KINDS)?;
            insert(&mut out, "source", string_value(&source));
            insert(&mut out, "host_kind", string_value(&host_kind));
            insert_opt(
                &mut out,
                "session_id",
                caught(object, "session_id", short_string).map(|v| string_value(&v)),
            );
        }
        "opened" => {
            let source = enum_value(object.get("source")?, SOURCES)?;
            let restored_draft = boolean_value(object.get("restored_draft")?)?;
            let host_kind = enum_value(object.get("host_kind")?, HOST_KINDS)?;
            insert(&mut out, "source", string_value(&source));
            insert(&mut out, "restored_draft", Value::Bool(restored_draft));
            insert(&mut out, "host_kind", string_value(&host_kind));
            insert_opt(
                &mut out,
                "session_id",
                caught(object, "session_id", short_string).map(|v| string_value(&v)),
            );
        }
        "closed" => {
            let source = enum_value(object.get("source")?, SOURCES)?;
            let outcome = enum_value(object.get("outcome")?, &["submitted", "abandoned"])?;
            let category = enum_value(object.get("category")?, &["bug", "suggestion", "other"])?;
            let has_text = boolean_value(object.get("has_text")?)?;
            let over_limit = boolean_value(object.get("over_limit")?)?;
            let media_count = clamped_count(object.get("media_count")?)?;
            let upload_session = boolean_value(object.get("upload_session")?)?;
            let upload_logs = boolean_value(object.get("upload_logs")?)?;
            let feedback_id = caught(object, "feedback_id", positive_int_id);
            let session_id = caught(object, "session_id", short_string);
            let host_kind = enum_value(object.get("host_kind")?, HOST_KINDS)?;
            insert(&mut out, "source", string_value(&source));
            insert(&mut out, "outcome", string_value(&outcome));
            insert(&mut out, "category", string_value(&category));
            insert(&mut out, "has_text", Value::Bool(has_text));
            insert(&mut out, "over_limit", Value::Bool(over_limit));
            insert(&mut out, "media_count", number_value(media_count));
            insert(&mut out, "upload_session", Value::Bool(upload_session));
            insert(&mut out, "upload_logs", Value::Bool(upload_logs));
            insert_opt(&mut out, "feedback_id", feedback_id.map(number_value));
            insert_opt(&mut out, "session_id", session_id.map(|v| string_value(&v)));
            insert(&mut out, "host_kind", string_value(&host_kind));
        }
        _ => return None,
    }
    Some(Value::Object(out))
}

// ---------------------------------------------------------------------------
// Per-event properties
//
// One function per variant of the `event` discriminated union, in TS order.
// Each mirrors its `z.object({ ... })` for `properties` and returns the parsed
// object with unknown keys stripped and `.catch(undefined)` fields dropped.
// ---------------------------------------------------------------------------

pub fn parse_action_invoked_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, ACTION_INVOKED_IDS)?;
    let source = enum_value(object.get("source")?, &["shortcut", "menu", "button"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "source", string_value(&source));
    Some(Value::Object(out))
}

pub fn parse_update_prompt_shown_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let mut out = serde_json::Map::new();
    insert_opt(&mut out, "version", caught(object, "version", capped_string).map(|v| string_value(&v)));
    insert_opt(&mut out, "channel", caught(object, "channel", |v| enum_value(v, CHANNEL_VALUES)).map(|v| string_value(&v)));
    Some(Value::Object(out))
}

pub fn parse_update_prompt_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, &["skip", "download", "restart", "retry", "open-installer"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    insert_opt(&mut out, "version", caught(object, "version", capped_string).map(|v| string_value(&v)));
    insert_opt(&mut out, "channel", caught(object, "channel", |v| enum_value(v, CHANNEL_VALUES)).map(|v| string_value(&v)));
    Some(Value::Object(out))
}

pub fn parse_cli_session_import_notice_shown_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_cli_session_import_notice_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, &["acknowledge", "dismiss"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    Some(Value::Object(out))
}

/// `['0', '1-3', '4-10', '11-30', '31+']` count bucket used by the CLI import events.
pub const COUNT_BUCKET_VALUES: &[&str] = &["0", "1-3", "4-10", "11-30", "31+"];

pub fn parse_cli_session_import_dialog_opened_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let source = enum_value(object.get("source")?, &["sidebar_menu"])?;
    let bucket = enum_value(object.get("candidate_count_bucket")?, COUNT_BUCKET_VALUES)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "source", string_value(&source));
    insert(&mut out, "candidate_count_bucket", string_value(&bucket));
    Some(Value::Object(out))
}

pub fn parse_cli_session_import_completed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let selected = enum_value(object.get("selected_count_bucket")?, COUNT_BUCKET_VALUES)?;
    let succeeded = enum_value(object.get("succeeded_count_bucket")?, COUNT_BUCKET_VALUES)?;
    let failed = enum_value(object.get("failed_count_bucket")?, COUNT_BUCKET_VALUES)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "selected_count_bucket", string_value(&selected));
    insert(&mut out, "succeeded_count_bucket", string_value(&succeeded));
    insert(&mut out, "failed_count_bucket", string_value(&failed));
    Some(Value::Object(out))
}

pub fn parse_forced_upgrade_prompt_shown_properties(value: &Value) -> Option<Value> {
    forced_upgrade_properties(object_of(value)?).map(Value::Object)
}

pub fn parse_forced_upgrade_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let mut out = forced_upgrade_properties(object)?;
    let action = enum_value(object.get("action")?, &["upgrade", "skip", "retry", "restart"])?;
    let trigger = enum_value(object.get("trigger")?, &["initial", "error"])?;
    let attempt = any_non_negative_int(object.get("attempt")?)?;
    let waited_ms = caught(object, "waited_ms", optional_duration);
    let error_stage = caught(object, "error_stage", |v| enum_value(v, &["check", "download", "install"]));
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "trigger", string_value(&trigger));
    insert(&mut out, "attempt", number_value(attempt));
    insert_opt(&mut out, "waited_ms", waited_ms.map(number_value));
    insert_opt(&mut out, "error_stage", error_stage.map(|v| string_value(&v)));
    Some(Value::Object(out))
}

pub fn parse_forced_upgrade_state_changed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let mut out = forced_upgrade_properties(object)?;
    let from_state = enum_value(
        object.get("from_state")?,
        &["idle", "prompt", "checking", "downloading", "downloaded", "installing", "error", "skipped"],
    )?;
    let to_state = enum_value(
        object.get("to_state")?,
        &["checking", "downloading", "downloaded", "installing", "error"],
    )?;
    let error_stage = caught(object, "error_stage", |v| enum_value(v, &["check", "download", "install"]));
    let error_class = caught(object, "error_class", capped_string);
    let attempt = any_non_negative_int(object.get("attempt")?)?;
    insert(&mut out, "from_state", string_value(&from_state));
    insert(&mut out, "to_state", string_value(&to_state));
    insert_opt(&mut out, "error_stage", error_stage.map(|v| string_value(&v)));
    insert_opt(&mut out, "error_class", error_class.map(|v| string_value(&v)));
    insert(&mut out, "attempt", number_value(attempt));
    Some(Value::Object(out))
}

pub fn parse_occupied_prompt_shown_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let opener_client = enum_value(object.get("opener_client")?, &["web", "desktop"])?;
    let mut out = serde_json::Map::new();
    insert_opt(&mut out, "holder_client", caught(object, "holder_client", capped_string).map(|v| string_value(&v)));
    insert(&mut out, "opener_client", string_value(&opener_client));
    Some(Value::Object(out))
}

pub fn parse_occupied_choice_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let choice = enum_value(object.get("choice")?, &["retry", "takeover", "cancel"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "choice", string_value(&choice));
    Some(Value::Object(out))
}

pub fn parse_session_stale_shown_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let opener_client = enum_value(object.get("opener_client")?, &["web", "desktop"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "opener_client", string_value(&opener_client));
    Some(Value::Object(out))
}

pub fn parse_onboarding_step_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let step = enum_value(object.get("step")?, &["preferences", "login"])?;
    let step_index = any_non_negative_int(object.get("step_index")?)?;
    let total_steps = positive_int(object.get("total_steps")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "step", string_value(&step));
    insert_opt(&mut out, "skipped", caught(object, "skipped", boolean_value).map(Value::Bool));
    insert(&mut out, "step_index", number_value(step_index));
    insert(&mut out, "total_steps", number_value(total_steps));
    insert_opt(&mut out, "duration_ms", caught(object, "duration_ms", optional_duration).map(number_value));
    Some(Value::Object(out))
}

pub fn parse_onboarding_completed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let total_duration_ms = optional_duration(object.get("total_duration_ms")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "total_duration_ms", number_value(total_duration_ms));
    Some(Value::Object(out))
}

pub fn parse_onboarding_abandoned_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let last_step = enum_value(object.get("last_step")?, &["preferences", "login"])?;
    let total_duration_ms = optional_duration(object.get("total_duration_ms")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "last_step", string_value(&last_step));
    insert(&mut out, "total_duration_ms", number_value(total_duration_ms));
    Some(Value::Object(out))
}

pub fn parse_oauth_login_step_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let stage = enum_value(
        object.get("stage")?,
        &["starting", "device-code", "success", "denied", "expired", "error"],
    )?;
    let method = enum_value(object.get("method")?, &["oauth", "api_key", "none"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "stage", string_value(&stage));
    insert_opt(&mut out, "ok", caught(object, "ok", boolean_value).map(Value::Bool));
    insert(&mut out, "method", string_value(&method));
    insert_opt(&mut out, "duration_ms", caught(object, "duration_ms", optional_duration).map(number_value));
    insert_opt(
        &mut out,
        "error_class",
        caught(object, "error_class", |v| {
            enum_value(v, &["start_failed", "poll_failed", "expired", "cancelled", "denied"])
        })
        .map(|v| string_value(&v)),
    );
    Some(Value::Object(out))
}

pub fn parse_native_feature_used_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let feature = enum_value(object.get("feature")?, &["workspace_drop", "workspace_picker", "open_in"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "feature", string_value(&feature));
    Some(Value::Object(out))
}

pub fn parse_approval_decision_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let decision = enum_value(
        object.get("decision")?,
        &[
            "approve",
            "approveSession",
            "reject",
            "approvePlan",
            "approveOption",
            "revisePlan",
            "rejectAndExit",
        ],
    )?;
    let via = enum_value(object.get("via")?, &["button", "number-key", "shortcut-key"])?;
    let request_id = caught(object, "request_id", capped_string);
    let mut out = serde_json::Map::new();
    insert(&mut out, "decision", string_value(&decision));
    insert(&mut out, "via", string_value(&via));
    insert_opt(&mut out, "request_id", request_id.map(|v| string_value(&v)));
    Some(Value::Object(out))
}

pub fn parse_session_menu_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(
        object.get("action")?,
        &[
            "copyAll",
            "copyFinalSummary",
            "copySessionId",
            "copySessionLink",
            "pin",
            "unpin",
            "rename",
            "fork",
            "export",
            "archive",
            "restore",
            "reload",
            "openChanges",
            "openPr",
            "togglePanel",
        ],
    )?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    Some(Value::Object(out))
}

pub fn parse_session_reload_result_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let result = enum_value(object.get("result")?, &["success", "busy", "archived", "error"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "result", string_value(&result));
    Some(Value::Object(out))
}

pub fn parse_session_emoji_changed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, &["set", "remove", "random"])?;
    let via = enum_value(object.get("via")?, &["menu", "icon"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "via", string_value(&via));
    Some(Value::Object(out))
}

pub fn parse_attachment_added_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let via = enum_value(object.get("via")?, &["drop", "click", "paste"])?;
    let size_bucket = enum_value(object.get("size_bucket")?, &["<1mb", "1-10mb", "10-50mb", "50mb+"])?;
    let count = attachment_count(object.get("count")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "via", string_value(&via));
    insert_opt(
        &mut out,
        "kind",
        caught(object, "kind", |v| enum_value(v, &["image", "video", "file"])).map(|v| string_value(&v)),
    );
    insert(&mut out, "size_bucket", string_value(&size_bucket));
    insert(&mut out, "count", number_value(count));
    Some(Value::Object(out))
}

pub fn parse_ui_element_toggled_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let element = enum_value(object.get("element")?, &["thinking_block", "tool_call"])?;
    let expanded = boolean_value(object.get("expanded")?)?;
    let sample_rate = literal_one(object.get("sample_rate")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "element", string_value(&element));
    insert(&mut out, "expanded", Value::Bool(expanded));
    insert(&mut out, "sample_rate", number_value(sample_rate));
    Some(Value::Object(out))
}

pub fn parse_session_created_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let kind = enum_value(object.get("kind")?, &["new", "resumed"])?;
    let source = enum_value(
        object.get("source")?,
        &[
            "sidebar",
            "shortcut",
            "menu",
            "jump_list",
            "tray",
            "notification",
            "search",
            "slash_command",
            "deep_link",
            "mention",
        ],
    )?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "kind", string_value(&kind));
    insert(&mut out, "source", string_value(&source));
    insert_opt(&mut out, "is_worktree", caught(object, "is_worktree", boolean_value).map(Value::Bool));
    insert_opt(
        &mut out,
        "worktree_origin",
        caught(object, "worktree_origin", |v| enum_value(v, &["product", "external"])).map(|v| string_value(&v)),
    );
    Some(Value::Object(out))
}

pub fn parse_worktree_remove_finished_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let trigger = enum_value(
        object.get("trigger")?,
        &["manage_panel", "delete_session", "cli_exit", "cli_panel"],
    )?;
    let outcome = enum_value(object.get("outcome")?, &["removed", "kept", "kept_in_use", "failed", "cancelled"])?;
    let batch_count = clamped_count(object.get("batch_count")?)?;
    let delete_branch = boolean_value(object.get("delete_branch")?)?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "trigger", string_value(&trigger));
    insert(&mut out, "outcome", string_value(&outcome));
    insert(&mut out, "batch_count", number_value(batch_count));
    insert(&mut out, "delete_branch", Value::Bool(delete_branch));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert_opt(
        &mut out,
        "worktree_origin",
        caught(object, "worktree_origin", |v| enum_value(v, &["product", "external"])).map(|v| string_value(&v)),
    );
    insert_opt(&mut out, "has_uncommitted", caught(object, "has_uncommitted", boolean_value).map(Value::Bool));
    insert_opt(
        &mut out,
        "unpushed_commits_bucket",
        caught(object, "unpushed_commits_bucket", |v| enum_value(v, &["0", "1-5", "6-20", "20+"])).map(|v| string_value(&v)),
    );
    insert_opt(
        &mut out,
        "failure_reason",
        caught(object, "failure_reason", |v| enum_value(v, &["in_use", "session_busy", "unknown"])).map(|v| string_value(&v)),
    );
    insert_opt(&mut out, "error_code", caught(object, "error_code", any_int).map(number_value));
    Some(Value::Object(out))
}

pub fn parse_worktree_entry_selected_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let source = enum_value(object.get("source")?, &["new_session_picker", "cli_flag", "slash_command"])?;
    let available = boolean_value(object.get("available")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "source", string_value(&source));
    insert(&mut out, "available", Value::Bool(available));
    insert_opt(
        &mut out,
        "availability",
        caught(object, "availability", |v| enum_value(v, WORKTREE_AVAILABILITY_VALUES)).map(|v| string_value(&v)),
    );
    insert_opt(
        &mut out,
        "unavailable_reason",
        caught(object, "unavailable_reason", |v| enum_value(v, WORKTREE_UNAVAILABLE_REASON_VALUES)).map(|v| string_value(&v)),
    );
    Some(Value::Object(out))
}

pub fn parse_worktree_entry_selector_opened_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let current_environment = enum_value(object.get("current_environment")?, &["local", "worktree"])?;
    let worktree_available = boolean_value(object.get("worktree_available")?)?;
    let availability = enum_value(object.get("availability")?, WORKTREE_AVAILABILITY_VALUES)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "current_environment", string_value(&current_environment));
    insert(&mut out, "worktree_available", Value::Bool(worktree_available));
    insert(&mut out, "availability", string_value(&availability));
    insert_opt(
        &mut out,
        "unavailable_reason",
        caught(object, "unavailable_reason", |v| enum_value(v, WORKTREE_UNAVAILABLE_REASON_VALUES)).map(|v| string_value(&v)),
    );
    insert_opt(&mut out, "has_cached_check", caught(object, "has_cached_check", boolean_value).map(Value::Bool));
    Some(Value::Object(out))
}

pub fn parse_worktree_manage_viewed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let project_count = clamped_count(object.get("project_count")?)?;
    let worktree_count = clamped_count(object.get("worktree_count")?)?;
    let total_size_bucket = enum_value(object.get("total_size_bucket")?, &["<100mb", "100mb-1gb", "1-5gb", "5gb+"])?;
    let disk_reminder_shown = boolean_value(object.get("disk_reminder_shown")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "project_count", number_value(project_count));
    insert(&mut out, "worktree_count", number_value(worktree_count));
    insert(&mut out, "total_size_bucket", string_value(&total_size_bucket));
    insert(&mut out, "disk_reminder_shown", Value::Bool(disk_reminder_shown));
    Some(Value::Object(out))
}

pub fn parse_worktree_artifact_opened_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let target = enum_value(object.get("target")?, &["changes", "pr"])?;
    let source = enum_value(object.get("source")?, &["info_panel", "session_row"])?;
    let outcome = enum_value(object.get("outcome")?, &["ok", "error"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "target", string_value(&target));
    insert(&mut out, "source", string_value(&source));
    insert(&mut out, "outcome", string_value(&outcome));
    Some(Value::Object(out))
}

/// `notification_shown` / `notification_clicked` share `{ kind }`.
pub fn parse_notification_kind_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let kind = enum_value(object.get("kind")?, &["turn_complete", "question", "approval"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "kind", string_value(&kind));
    Some(Value::Object(out))
}

pub fn parse_search_opened_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_search_executed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let scope = literal_value(object.get("scope")?, "current_session")?;
    let bucket = enum_value(object.get("result_count_bucket")?, &["0", "1-10", "11-50", "50+"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "scope", string_value(&scope));
    insert(&mut out, "result_count_bucket", string_value(&bucket));
    Some(Value::Object(out))
}

pub fn parse_logout_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_identity_switch_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let from_type = enum_value(object.get("from_type")?, &["personal", "enterprise"])?;
    let to_type = enum_value(object.get("to_type")?, &["personal", "enterprise"])?;
    let enterprise_id = capped_128_string(object.get("enterprise_id")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "from_type", string_value(&from_type));
    insert(&mut out, "to_type", string_value(&to_type));
    insert(&mut out, "enterprise_id", string_value(&enterprise_id));
    Some(Value::Object(out))
}

pub fn parse_plan_usage_card_viewed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let bucket = enum_value(object.get("usage_bucket")?, &["ok", "warn", "danger"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "usage_bucket", string_value(&bucket));
    Some(Value::Object(out))
}

pub fn parse_upgrade_clicked_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_telemetry_consent_changed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let enabled = boolean_value(object.get("enabled")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "enabled", Value::Bool(enabled));
    Some(Value::Object(out))
}

pub fn parse_renderer_error_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let error_class = short_string(object.get("error_class")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "error_class", string_value(&error_class));
    insert_opt(&mut out, "source", optional_strict(object, "source", |v| enum_value(v, &["window", "rejection", "vue"]))?.map(|v| string_value(&v)));
    insert_opt(&mut out, "fingerprint", optional_strict(object, "fingerprint", short_string)?.map(|v| string_value(&v)));
    insert_opt(&mut out, "top_frame", optional_strict(object, "top_frame", short_string)?.map(|v| string_value(&v)));
    insert_opt(&mut out, "phase", optional_strict(object, "phase", |v| enum_value(v, &["boot", "running"]))?.map(|v| string_value(&v)));
    Some(Value::Object(out))
}

pub fn parse_connection_lost_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_connection_restored_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let duration_ms = capped_day_ms(object.get("duration_ms")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "duration_ms", number_value(duration_ms));
    Some(Value::Object(out))
}

pub fn parse_workspace_added_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let workspace_count = capped_workspace_count(object.get("workspace_count")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "workspace_count", number_value(workspace_count));
    Some(Value::Object(out))
}

pub fn parse_workspace_created_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let count = roots_count(object.get("roots_count")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "roots_count", number_value(count));
    Some(Value::Object(out))
}

/// `workspace_dir_added` / `workspace_dir_removed` share `{ source }`.
pub fn parse_workspace_dir_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let source = enum_value(object.get("source")?, &["registry", "project-config"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "source", string_value(&source));
    Some(Value::Object(out))
}

pub fn parse_workspace_removed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let workspace_count = capped_workspace_count(object.get("workspace_count")?)?;
    let kind = enum_value(object.get("kind")?, &["wd", "wm"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "workspace_count", number_value(workspace_count));
    insert(&mut out, "kind", string_value(&kind));
    Some(Value::Object(out))
}

pub fn parse_file_tree_root_switched_properties(value: &Value) -> Option<Value> {
    object_of(value)?;
    Some(Value::Object(serde_json::Map::new()))
}

pub fn parse_session_busy_longtasks_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let session_id = short_string(object.get("session_id")?)?;
    let longtask_count = clamped_count(object.get("longtask_count")?)?;
    let longtask_total_ms = clamped_perf_ms(object.get("longtask_total_ms")?)?;
    let longtask_max_ms = clamped_perf_ms(object.get("longtask_max_ms")?)?;
    let busy_duration_ms = clamped_perf_ms(object.get("busy_duration_ms")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "session_id", string_value(&session_id));
    insert(&mut out, "longtask_count", number_value(longtask_count));
    insert(&mut out, "longtask_total_ms", number_value(longtask_total_ms));
    insert(&mut out, "longtask_max_ms", number_value(longtask_max_ms));
    insert(&mut out, "busy_duration_ms", number_value(busy_duration_ms));
    Some(Value::Object(out))
}

pub fn parse_session_open_timing_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let session_id = short_string(object.get("session_id")?)?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let cached = boolean_value(object.get("cached")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "session_id", string_value(&session_id));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert(&mut out, "cached", Value::Bool(cached));
    Some(Value::Object(out))
}

/// Common base of the three prediction events.
fn prediction_base(object: &serde_json::Map<String, Value>) -> Option<serde_json::Map<String, Value>> {
    let prediction_id = short_string(object.get("prediction_id")?)?;
    let turn_id = any_non_negative_int(object.get("turn_id")?)?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let prediction_chars = clamped_count(object.get("prediction_chars")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "prediction_id", string_value(&prediction_id));
    insert(&mut out, "turn_id", number_value(turn_id));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert(&mut out, "prediction_chars", number_value(prediction_chars));
    Some(out)
}

pub fn parse_prediction_shown_properties(value: &Value) -> Option<Value> {
    prediction_base(object_of(value)?).map(Value::Object)
}

pub fn parse_prediction_accepted_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let mut out = prediction_base(object)?;
    let key = enum_value(object.get("key")?, &["tab", "right"])?;
    insert(&mut out, "key", string_value(&key));
    Some(Value::Object(out))
}

pub fn parse_prediction_submitted_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let mut out = prediction_base(object)?;
    let edited = boolean_value(object.get("edited")?)?;
    insert(&mut out, "edited", Value::Bool(edited));
    Some(Value::Object(out))
}

pub fn parse_feedback_submit_result_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let kind = enum_value(object.get("kind")?, &["global", "turn_details"])?;
    let outcome = enum_value(object.get("outcome")?, &["succeeded", "failed", "aborted"])?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let upload_session = boolean_value(object.get("upload_session")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "kind", string_value(&kind));
    insert(&mut out, "outcome", string_value(&outcome));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert(&mut out, "upload_session", Value::Bool(upload_session));
    insert_opt(&mut out, "upload_logs", caught(object, "upload_logs", boolean_value).map(Value::Bool));
    insert_opt(&mut out, "media_count", caught(object, "media_count", clamped_count).map(number_value));
    insert_opt(&mut out, "feedback_id", caught(object, "feedback_id", positive_int_id).map(number_value));
    insert_opt(&mut out, "session_id", caught(object, "session_id", short_string).map(|v| string_value(&v)));
    insert_opt(
        &mut out,
        "host_kind",
        caught(object, "host_kind", |v| enum_value(v, &["local", "ssh", "none"])).map(|v| string_value(&v)),
    );
    feedback_client_error_properties(object, &mut out);
    Some(Value::Object(out))
}

pub fn parse_feedback_attachment_upload_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let emitter = literal_value(object.get("emitter")?, "client")?;
    let attachment_kind = enum_value(object.get("attachment_kind")?, &["session", "diagnostics", "media"])?;
    let stage = enum_value(object.get("stage")?, &["validation", "authorize", "collect", "upload"])?;
    let outcome = enum_value(
        object.get("outcome")?,
        &["succeeded", "failed", "aborted", "skipped", "validation_rejected"],
    )?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let attempt = enum_value(object.get("attempt")?, &["initial", "retry"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "emitter", string_value(&emitter));
    insert(&mut out, "attachment_kind", string_value(&attachment_kind));
    insert(&mut out, "stage", string_value(&stage));
    insert(&mut out, "outcome", string_value(&outcome));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert_opt(&mut out, "feedback_id", caught(object, "feedback_id", positive_int_id).map(number_value));
    insert_opt(&mut out, "upload_id", caught(object, "upload_id", positive_int_id).map(number_value));
    insert(&mut out, "attempt", string_value(&attempt));
    insert_opt(&mut out, "session_id", caught(object, "session_id", short_string).map(|v| string_value(&v)));
    insert_opt(
        &mut out,
        "host_kind",
        caught(object, "host_kind", |v| enum_value(v, &["local", "ssh"])).map(|v| string_value(&v)),
    );
    insert_opt(
        &mut out,
        "media_kind",
        caught(object, "media_kind", |v| enum_value(v, &["image", "video"])).map(|v| string_value(&v)),
    );
    insert_opt(&mut out, "size_bytes", caught(object, "size_bytes", safe_non_negative_int).map(number_value));
    feedback_client_error_properties(object, &mut out);
    Some(Value::Object(out))
}

pub fn parse_reply_feedback_action_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, &["up", "down", "cancel"])?;
    let outcome = enum_value(object.get("outcome")?, &["succeeded", "failed", "blocked", "aborted"])?;
    let duration_ms = clamped_perf_ms(object.get("duration_ms")?)?;
    let session_id = short_string(object.get("session_id")?)?;
    let turn_id = short_string(object.get("turn_id")?)?;
    let reply_id = short_string(object.get("reply_id")?)?;
    let host_kind = enum_value(object.get("host_kind")?, &["local", "ssh"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "outcome", string_value(&outcome));
    insert(&mut out, "duration_ms", number_value(duration_ms));
    insert_opt(&mut out, "feedback_id", caught(object, "feedback_id", positive_int_id).map(number_value));
    insert(&mut out, "session_id", string_value(&session_id));
    insert(&mut out, "turn_id", string_value(&turn_id));
    insert(&mut out, "reply_id", string_value(&reply_id));
    insert(&mut out, "host_kind", string_value(&host_kind));
    feedback_client_error_properties(object, &mut out);
    Some(Value::Object(out))
}

pub fn parse_reply_feedback_popover_closed_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let outcome = enum_value(object.get("outcome")?, &["submitted", "abandoned"])?;
    let close_reason = enum_value(
        object.get("close_reason")?,
        &[
            "submitted",
            "cancelled_rating",
            "switched_session",
            "left_chat",
            "opened_dialog",
            "dismissed",
            "error",
            "account_switched",
            "unmounted",
        ],
    )?;
    let has_draft = boolean_value(object.get("has_draft")?)?;
    let reason_count = clamped_count(object.get("reason_count")?)?;
    let has_text = boolean_value(object.get("has_text")?)?;
    let over_limit = boolean_value(object.get("over_limit")?)?;
    let form_source = enum_value(object.get("form_source")?, &["remote", "builtin", "loading"])?;
    let session_id = short_string(object.get("session_id")?)?;
    let turn_id = short_string(object.get("turn_id")?)?;
    let reply_id = short_string(object.get("reply_id")?)?;
    let host_kind = enum_value(object.get("host_kind")?, &["local", "ssh"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "outcome", string_value(&outcome));
    insert(&mut out, "close_reason", string_value(&close_reason));
    insert(&mut out, "has_draft", Value::Bool(has_draft));
    insert(&mut out, "reason_count", number_value(reason_count));
    insert(&mut out, "has_text", Value::Bool(has_text));
    insert(&mut out, "over_limit", Value::Bool(over_limit));
    insert(&mut out, "form_source", string_value(&form_source));
    insert_opt(&mut out, "feedback_id", caught(object, "feedback_id", positive_int_id).map(number_value));
    insert(&mut out, "session_id", string_value(&session_id));
    insert(&mut out, "turn_id", string_value(&turn_id));
    insert(&mut out, "reply_id", string_value(&reply_id));
    insert(&mut out, "host_kind", string_value(&host_kind));
    Some(Value::Object(out))
}

pub fn parse_webbridge_guide_show_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let plugin_id = literal_value(object.get("plugin_id")?, "kimi-webbridge")?;
    let entry = enum_value(object.get("entry")?, &["install", "detail"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "plugin_id", string_value(&plugin_id));
    insert(&mut out, "entry", string_value(&entry));
    Some(Value::Object(out))
}

pub fn parse_webbridge_guide_click_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let plugin_id = literal_value(object.get("plugin_id")?, "kimi-webbridge")?;
    let action = enum_value(object.get("action")?, &["chrome", "edge", "later", "done"])?;
    let connected = boolean_value(object.get("connected")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "plugin_id", string_value(&plugin_id));
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "connected", Value::Bool(connected));
    Some(Value::Object(out))
}

pub fn parse_webbridge_connect_result_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let plugin_id = literal_value(object.get("plugin_id")?, "kimi-webbridge")?;
    let connected = boolean_value(object.get("connected")?)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "plugin_id", string_value(&plugin_id));
    insert(&mut out, "connected", Value::Bool(connected));
    insert_opt(&mut out, "duration_ms", caught(object, "duration_ms", optional_duration).map(number_value));
    Some(Value::Object(out))
}

pub fn parse_cu_permission_click_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let plugin_id = literal_value(object.get("plugin_id")?, "kimi-cu")?;
    let entry = enum_value(object.get("entry")?, &["install", "detail"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "plugin_id", string_value(&plugin_id));
    insert(&mut out, "entry", string_value(&entry));
    Some(Value::Object(out))
}

pub fn parse_cu_permission_result_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let plugin_id = literal_value(object.get("plugin_id")?, "kimi-cu")?;
    let accessibility_granted = boolean_value(object.get("accessibility_granted")?)?;
    let screen_granted = boolean_value(object.get("screen_granted")?)?;
    let result = enum_value(object.get("result")?, &["granted", "partial", "cancelled"])?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "plugin_id", string_value(&plugin_id));
    insert(&mut out, "accessibility_granted", Value::Bool(accessibility_granted));
    insert(&mut out, "screen_granted", Value::Bool(screen_granted));
    insert(&mut out, "result", string_value(&result));
    Some(Value::Object(out))
}

// ---------------------------------------------------------------------------
// The event discriminator
// ---------------------------------------------------------------------------

/// `rendererTrackEventSchema`: validates `{ event, properties }` and returns
/// the parsed object `{ event, properties }` (unknown keys stripped), or
/// `None` where the TS `safeParse` would fail.
pub fn renderer_track_event_schema(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let event = object.get("event")?.as_str()?;
    let properties = object.get("properties")?;
    let parsed_properties = parse_renderer_event_properties(event, properties)?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "event", string_value(event));
    insert(&mut out, "properties", parsed_properties);
    Some(Value::Object(out))
}

/// `rendererTrackEventSchema.parse`: the validated event, or an error naming
/// the TS path segment for the first failure.
pub fn parse_renderer_track_event(value: &Value) -> Result<Value, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "rendererTrackEvent: expected object".to_string())?;
    let event = object
        .get("event")
        .and_then(Value::as_str)
        .ok_or_else(|| "rendererTrackEvent: event: expected string".to_string())?;
    if !RENDERER_EVENT_NAMES.contains(&event) {
        return Err(format!("rendererTrackEvent: event: unknown event {event:?}"));
    }
    let properties = object
        .get("properties")
        .ok_or_else(|| "rendererTrackEvent: properties: required".to_string())?;
    let parsed_properties = parse_renderer_event_properties(event, properties)
        .ok_or_else(|| format!("rendererTrackEvent: properties: invalid for {event:?}"))?;
    let mut out = serde_json::Map::new();
    insert(&mut out, "event", string_value(event));
    insert(&mut out, "properties", parsed_properties);
    Ok(Value::Object(out))
}

pub fn parse_desktop_announcement_properties(value: &Value) -> Option<Value> {
    let object = object_of(value)?;
    let action = enum_value(object.get("action")?, &["shown", "click", "close"])?;
    let announcement_id = capped_128_string(object.get("announcement_id")?)?;
    let button_action = caught(object, "button_action", capped_string);
    let close_method = caught(object, "close_method", |v| enum_value(v, &["button", "dismiss"]));
    let mut out = serde_json::Map::new();
    insert(&mut out, "action", string_value(&action));
    insert(&mut out, "announcement_id", string_value(&announcement_id));
    insert_opt(&mut out, "button_action", button_action.map(|v| string_value(&v)));
    insert_opt(&mut out, "close_method", close_method.map(|v| string_value(&v)));
    Some(Value::Object(out))
}

fn parse_renderer_event_properties(event: &str, properties: &Value) -> Option<Value> {
    let parsed = match event {
        "action_invoked" => parse_action_invoked_properties(properties),
        "update_prompt_shown" => parse_update_prompt_shown_properties(properties),
        "update_prompt_action" => parse_update_prompt_action_properties(properties),
        "cli_session_import_notice_shown" => parse_cli_session_import_notice_shown_properties(properties),
        "cli_session_import_notice_action" => parse_cli_session_import_notice_action_properties(properties),
        "cli_session_import_dialog_opened" => parse_cli_session_import_dialog_opened_properties(properties),
        "cli_session_import_completed" => parse_cli_session_import_completed_properties(properties),
        "desktop_announcement" => parse_desktop_announcement_properties(properties),
        "forced_upgrade_prompt_shown" => parse_forced_upgrade_prompt_shown_properties(properties),
        "forced_upgrade_action" => parse_forced_upgrade_action_properties(properties),
        "forced_upgrade_state_changed" => parse_forced_upgrade_state_changed_properties(properties),
        "occupied_prompt_shown" => parse_occupied_prompt_shown_properties(properties),
        "occupied_choice" => parse_occupied_choice_properties(properties),
        "session_stale_shown" => parse_session_stale_shown_properties(properties),
        "onboarding_step" => parse_onboarding_step_properties(properties),
        "onboarding_completed" => parse_onboarding_completed_properties(properties),
        "onboarding_abandoned" => parse_onboarding_abandoned_properties(properties),
        "oauth_login_step" => parse_oauth_login_step_properties(properties),
        "shortcut_binding_changed" => parse_shortcut_binding_changed_properties(properties),
        "settings_changed" => parse_settings_changed_properties(properties),
        "native_feature_used" => parse_native_feature_used_properties(properties),
        "approval_decision" => parse_approval_decision_properties(properties),
        "session_menu_action" => parse_session_menu_action_properties(properties),
        "session_reload_result" => parse_session_reload_result_properties(properties),
        "session_emoji_changed" => parse_session_emoji_changed_properties(properties),
        "attachment_added" => parse_attachment_added_properties(properties),
        "ui_element_toggled" => parse_ui_element_toggled_properties(properties),
        "session_created" => parse_session_created_properties(properties),
        "worktree_remove_finished" => parse_worktree_remove_finished_properties(properties),
        "worktree_entry_selected" => parse_worktree_entry_selected_properties(properties),
        "worktree_entry_selector_opened" => parse_worktree_entry_selector_opened_properties(properties),
        "worktree_manage_viewed" => parse_worktree_manage_viewed_properties(properties),
        "worktree_artifact_opened" => parse_worktree_artifact_opened_properties(properties),
        "notification_shown" | "notification_clicked" => parse_notification_kind_properties(properties),
        "search_opened" => parse_search_opened_properties(properties),
        "search_executed" => parse_search_executed_properties(properties),
        "logout" => parse_logout_properties(properties),
        "identity_switch" => parse_identity_switch_properties(properties),
        "plan_usage_card_viewed" => parse_plan_usage_card_viewed_properties(properties),
        "upgrade_clicked" => parse_upgrade_clicked_properties(properties),
        "telemetry_consent_changed" => parse_telemetry_consent_changed_properties(properties),
        "renderer_error" => parse_renderer_error_properties(properties),
        "connection_lost" => parse_connection_lost_properties(properties),
        "connection_restored" => parse_connection_restored_properties(properties),
        "workspace_added" => parse_workspace_added_properties(properties),
        "workspace_created" => parse_workspace_created_properties(properties),
        "workspace_dir_added" | "workspace_dir_removed" => parse_workspace_dir_properties(properties),
        "workspace_removed" => parse_workspace_removed_properties(properties),
        "file_tree_root_switched" => parse_file_tree_root_switched_properties(properties),
        "remote_control_action" => parse_remote_control_action_properties(properties),
        "session_busy_longtasks" => parse_session_busy_longtasks_properties(properties),
        "session_open_timing" => parse_session_open_timing_properties(properties),
        "prediction_shown" => parse_prediction_shown_properties(properties),
        "prediction_accepted" => parse_prediction_accepted_properties(properties),
        "prediction_submitted" => parse_prediction_submitted_properties(properties),
        "feedback_submit_result" => parse_feedback_submit_result_properties(properties),
        "feedback_attachment_upload" => parse_feedback_attachment_upload_properties(properties),
        "global_feedback_dialog" => parse_global_feedback_dialog_properties(properties),
        "reply_feedback_action" => parse_reply_feedback_action_properties(properties),
        "reply_feedback_popover_closed" => parse_reply_feedback_popover_closed_properties(properties),
        "webbridge_guide_show" => parse_webbridge_guide_show_properties(properties),
        "webbridge_guide_click" => parse_webbridge_guide_click_properties(properties),
        "webbridge_connect_result" => parse_webbridge_connect_result_properties(properties),
        "cu_permission_click" => parse_cu_permission_click_properties(properties),
        "cu_permission_result" => parse_cu_permission_result_properties(properties),
        _ => None,
    };
    parsed
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(event: &str, properties: Value) -> Option<Value> {
        renderer_track_event_schema(&json!({ "event": event, "properties": properties }))
    }

    #[core::prelude::v1::test]
    fn event_names_cover_the_discriminator() {
        assert_eq!(RENDERER_EVENT_NAMES.len(), 67);
        let mut unique = RENDERER_EVENT_NAMES.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), RENDERER_EVENT_NAMES.len());
        assert!(parse_renderer_track_event(&json!({ "event": "nope", "properties": {} })).is_err());
        assert!(parse_renderer_track_event(&json!({ "event": "logout", "properties": {} })).is_ok());
    }

    #[core::prelude::v1::test]
    fn rejects_unknown_event_and_bad_properties() {
        assert!(parse("not_an_event", json!({})).is_none());
        assert!(parse("logout", json!({})).is_some());
        assert!(parse("logout", json!([])).is_none());
    }

    #[core::prelude::v1::test]
    fn action_invoked_uses_action_ids() {
        let parsed = parse("action_invoked", json!({ "action": "newSession", "source": "menu" })).unwrap();
        assert_eq!(parsed["properties"], json!({ "action": "newSession", "source": "menu" }));
        assert!(parse("action_invoked", json!({ "action": "nope", "source": "menu" })).is_none());
        assert!(parse("action_invoked", json!({ "action": "newSession", "source": "tray" })).is_none());
    }

    #[core::prelude::v1::test]
    fn catch_fallbacks_stay_optional() {
        let parsed = parse("update_prompt_shown", json!({})).unwrap();
        assert_eq!(parsed["properties"], json!({}));
        let parsed = parse("update_prompt_shown", json!({ "version": "1.0.0", "channel": "stable" })).unwrap();
        assert_eq!(parsed["properties"], json!({ "version": "1.0.0", "channel": "stable" }));
        let parsed = parse("update_prompt_shown", json!({ "version": "x".repeat(65), "channel": "beta" })).unwrap();
        assert_eq!(parsed["properties"], json!({}));
        let parsed = parse("occupied_prompt_shown", json!({ "holder_client": 7, "opener_client": "web" })).unwrap();
        assert_eq!(parsed["properties"], json!({ "opener_client": "web" }));
    }

    #[core::prelude::v1::test]
    fn clamped_numbers_reject_negatives_and_clamp() {
        let parsed = parse("workspace_created", json!({ "roots_count": 2 })).unwrap();
        assert_eq!(parsed["properties"], json!({ "roots_count": 2 }));
        assert!(parse("workspace_created", json!({ "roots_count": 0 })).is_none());
        assert!(parse("workspace_created", json!({ "roots_count": 65 })).is_none());
        assert!(parse("workspace_created", json!({ "roots_count": 1.5 })).is_none());
        let parsed = parse(
            "session_busy_longtasks",
            json!({ "session_id": "s", "longtask_count": 2_000_000, "longtask_total_ms": 100_000_000, "longtask_max_ms": 5, "busy_duration_ms": 0 }),
        )
        .unwrap();
        assert_eq!(parsed["properties"]["longtask_count"], json!(1_000_000));
        assert_eq!(parsed["properties"]["longtask_total_ms"], json!(86_400_000));
    }

    #[core::prelude::v1::test]
    fn strict_optional_fields_reject_bad_values() {
        let parsed = parse("renderer_error", json!({ "error_class": "TypeError", "phase": "boot" })).unwrap();
        assert_eq!(parsed["properties"]["phase"], "boot");
        assert!(parse("renderer_error", json!({ "error_class": "TypeError", "phase": "nope" })).is_none());
        assert!(parse("renderer_error", json!({ "error_class": "" })).is_none());
    }

    #[core::prelude::v1::test]
    fn nested_unions_discriminate() {
        let parsed = parse(
            "shortcut_binding_changed",
            json!({ "action": "*", "op": "reset_all", "had_conflict": "yes" }),
        )
        .unwrap();
        assert_eq!(parsed["properties"], json!({ "action": "*", "op": "reset_all" }));
        assert!(parse("shortcut_binding_changed", json!({ "action": "summonApp", "op": "reset_all" })).is_none());
        assert!(parse("shortcut_binding_changed", json!({ "action": "summonApp", "op": "assign" })).is_some());

        let parsed = parse(
            "settings_changed",
            json!({ "key": "browser-default-zoom", "value": "125", "source_panel": "settings" }),
        )
        .unwrap();
        assert_eq!(parsed["properties"], json!({ "key": "browser-default-zoom", "value": "125", "source_panel": "settings" }));
        assert!(parse("settings_changed", json!({ "key": "browser-default-zoom", "value": "130" })).is_none());
        assert!(parse("settings_changed", json!({ "key": "unknown", "value": "on" })).is_none());
        assert!(parse("settings_changed", json!({ "key": "font-terminal-size", "value": "33" })).is_none());
        assert!(parse("settings_changed", json!({ "key": "font-terminal-size", "value": "default" })).is_some());

        let parsed = parse("remote_control_action", json!({ "action": "refresh_devices", "extra": 1 })).unwrap();
        assert_eq!(parsed["properties"], json!({ "action": "refresh_devices" }));
        assert!(parse("remote_control_action", json!({ "action": "open_link" })).is_none());
    }

    #[core::prelude::v1::test]
    fn utf16_lengths_match_javascript() {
        assert_eq!(utf16_len("abc"), 3);
        assert_eq!(utf16_len("😀"), 2);
        assert!(short_string(&json!("😀".repeat(32))).is_some());
        assert!(short_string(&json!("😀".repeat(33))).is_none());
    }

    #[core::prelude::v1::test]
    fn terminal_font_size_pattern() {
        for ok in ["9", "10", "19", "20", "29", "30", "31", "32"] {
            assert!(is_terminal_font_size(ok), "{ok}");
        }
        for bad in ["", "8", "33", "1", "100", "a", "09"] {
            assert!(!is_terminal_font_size(bad), "{bad}");
        }
    }

    #[core::prelude::v1::test]
    fn unknown_keys_are_stripped() {
        let parsed = parse("telemetry_consent_changed", json!({ "enabled": true, "extra": 1 })).unwrap();
        assert_eq!(parsed["properties"], json!({ "enabled": true }));
    }
}
