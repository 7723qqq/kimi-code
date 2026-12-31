//! Port of `packages/app-core/src/lib/storage.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn electron_ui_state_path() -> Option<std::path::PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        std::path::PathBuf::from(appdata)
            .join("kimi-code-app")
            .join("ui-state.json"),
    )
}

pub fn local_day_key(ms: i64) -> String {
    let (y, m, d, _, _) = local_civil_from_unix_secs(ms.div_euclid(1000));
    format!("{y:04}-{m:02}-{d:02}")
}

pub const NEW_SESSION_SCOPE: &str = "__new__";

/// TS `composerSessionScope`: sessions are keyed by id, drafts by `__new__`.
pub fn composer_session_scope(sid: Option<&str>) -> String {
    match sid {
        Some(id) if !id.is_empty() => id.to_string(),
        _ => NEW_SESSION_SCOPE.to_string(),
    }
}

pub fn draft_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft.{}", composer_session_scope(sid))
}

pub fn attachment_draft_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.attachment-draft.{}", composer_session_scope(sid))
}

pub fn draft_attachments_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft-atts.{}", composer_session_scope(sid))
}

pub fn draft_snapshot_storage_key(sid: Option<&str>) -> String {
    format!("kimi-web.draft-snapshot.{}", composer_session_scope(sid))
}

pub fn browser_day_label(day: &str, locale: &str) -> String {
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let today = local_day_key(now_ms);
    let (ny, nm, nd, _, _) = local_civil_from_unix_secs(now_ms.div_euclid(1000));
    let (yy, ym, yd) = epoch_to_ymd((days_from_civil(ny, nm as i64, nd as i64) - 1) * 86400);
    let yesterday = format!("{yy:04}-{ym:02}-{yd:02}");
    if day == today {
        if locale == "en" { "Today".to_string() } else { "今天".to_string() }
    } else if day == yesterday {
        if locale == "en" { "Yesterday".to_string() } else { "昨天".to_string() }
    } else {
        day.to_string()
    }
}

pub fn format_epoch_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y_base = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y_base + 1 } else { y_base };
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", tod / 3600, (tod % 3600) / 60)
}

#[cfg(windows)]
pub fn read_local_json(file: &str) -> Value {
    let path = kimi_home().join(file);
    match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text).unwrap_or_else(|_| json!({})),
        Err(_) => json!({}),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserTabTitleToken {
    Workspace,
    Session,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTabTitleSegment {
    pub id: BrowserTabTitleToken,
    pub enabled: bool,
}

pub fn default_browser_tab_title_segments() -> Vec<BrowserTabTitleSegment> {
    vec![
        BrowserTabTitleSegment {
            id: BrowserTabTitleToken::Workspace,
            enabled: true,
        },
        BrowserTabTitleSegment {
            id: BrowserTabTitleToken::Session,
            enabled: true,
        },
    ]
}

pub fn normalize_browser_tab_title_segments(parsed: Option<&Value>) -> Vec<BrowserTabTitleSegment> {
    let Some(Value::Array(items)) = parsed else {
        return default_browser_tab_title_segments();
    };
    let mut seen: Vec<BrowserTabTitleToken> = Vec::new();
    let mut out: Vec<BrowserTabTitleSegment> = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else { continue };
        let id = match obj.get("id").and_then(Value::as_str) {
            Some("workspace") => BrowserTabTitleToken::Workspace,
            Some("session") => BrowserTabTitleToken::Session,
            _ => continue,
        };
        let Some(enabled) = obj.get("enabled").and_then(Value::as_bool) else {
            continue;
        };
        if seen.contains(&id) {
            continue;
        }
        seen.push(id);
        out.push(BrowserTabTitleSegment { id, enabled });
    }
    for def in default_browser_tab_title_segments() {
        if !seen.contains(&def.id) {
            out.push(def);
        }
    }
    out
}

pub fn parse_browser_tab_title_segments(raw: Option<&str>) -> Vec<BrowserTabTitleSegment> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return default_browser_tab_title_segments();
    };
    match serde_json::from_str::<Value>(raw) {
        Ok(parsed) => normalize_browser_tab_title_segments(Some(&parsed)),
        Err(_) => default_browser_tab_title_segments(),
    }
}

pub fn format_browser_tab_title_mode(segments: &[BrowserTabTitleSegment]) -> &'static str {
    let enabled: Vec<BrowserTabTitleToken> = segments
        .iter()
        .filter(|segment| segment.enabled)
        .map(|segment| segment.id)
        .collect();
    if enabled.len() == 2 {
        return if enabled[0] == BrowserTabTitleToken::Session {
            "session-workspace"
        } else {
            "workspace-session"
        };
    }
    if enabled.len() == 1 {
        return if enabled[0] == BrowserTabTitleToken::Session {
            "session"
        } else {
            "workspace"
        };
    }
    "none"
}

#[cfg(test)]
mod browser_tab_title_tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn parses_and_normalizes_segments() {
        assert_eq!(
            parse_browser_tab_title_segments(None),
            default_browser_tab_title_segments()
        );
        assert_eq!(
            parse_browser_tab_title_segments(Some("not json")),
            default_browser_tab_title_segments()
        );
        let parsed = parse_browser_tab_title_segments(Some(
            r#"[{"id":"session","enabled":false},{"id":"session","enabled":true},{"id":"bogus","enabled":true}]"#,
        ));
        assert_eq!(
            parsed,
            vec![
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: false },
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Workspace, enabled: true },
            ]
        );
        assert_eq!(
            normalize_browser_tab_title_segments(Some(&json!({"not":"array"}))),
            default_browser_tab_title_segments()
        );
    }

    #[core::prelude::v1::test]
    fn formats_tab_title_mode() {
        let seg = |id, enabled| BrowserTabTitleSegment { id, enabled };
        use BrowserTabTitleToken::{Session, Workspace};
        assert_eq!(
            format_browser_tab_title_mode(&[seg(Workspace, true), seg(Session, true)]),
            "workspace-session"
        );
        assert_eq!(
            format_browser_tab_title_mode(&[seg(Session, true), seg(Workspace, true)]),
            "session-workspace"
        );
        assert_eq!(format_browser_tab_title_mode(&[seg(Session, true), seg(Workspace, false)]), "session");
        assert_eq!(format_browser_tab_title_mode(&[seg(Session, false), seg(Workspace, false)]), "none");
    }
}

// --- storage.ts: STORAGE_KEYS + preference bindings + loaders ---

use std::collections::BTreeMap;

use super::safe_storage::{safe_get_json, safe_get_string, safe_remove, safe_set_json, safe_set_string, StringStorage};
use super::ui_preferences::UiPrefSync;
use super::workspace_order::WorkspaceSortMode;
use super::root_key::workspaceRootKey;

pub const STORAGE_KEY_PERMISSION: &str = "kimi-web.permission";
pub const STORAGE_KEY_PERMISSION_BY_SESSION: &str = "kimi-web.permission-by-session";
pub const STORAGE_KEY_PERMISSION_EXPLICIT: &str = "kimi-web.permission-explicit";
pub const STORAGE_KEY_PERMISSION_STICKY_AT: &str = "kimi-web.permission-sticky-at";
pub const STORAGE_KEY_PERMISSION_DAEMON_DEFAULT: &str = "kimi-web.permission-daemon-default";
pub const STORAGE_KEY_ACTIVE_WORKSPACE: &str = "kimi-active-workspace";
pub const STORAGE_KEY_PLAN_ARMED: &str = "kimi-web.plan-armed";
pub const STORAGE_KEY_SWARM_MODE: &str = "kimi-web.swarm-mode";
pub const STORAGE_KEY_TOWER_MODE: &str = "kimi-web.tower-mode";
pub const STORAGE_KEY_GOAL_MODE: &str = "kimi-web.goal-mode";
pub const STORAGE_KEY_FONT_SCALE: &str = "kimi-web.font-scale";
pub const STORAGE_KEY_FONT_PREFS: &str = "kimi-web.fonts";
pub const STORAGE_KEY_RECENT_MODELS: &str = "kimi-web.recent-models";
pub const STORAGE_KEY_RECENT_EMOJIS: &str = "kimi-web.recent-emojis";
pub const STORAGE_KEY_RUNNING_SEND_MODE: &str = "kimi-web.running-send-mode";
pub const STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN: &str = "kimi-web.running-send-steer-tip-seen";
pub const STORAGE_KEY_UNREAD: &str = "kimi-web.unread";
pub const STORAGE_KEY_MANUAL_UNREAD: &str = "kimi-web.manual-unread";
pub const STORAGE_KEY_ONBOARDED: &str = "kimi-web.onboarded";
pub const STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED: &str = "kimi-web.cli-session-import-notice-dismissed";
pub const STORAGE_KEY_COLOR_SCHEME: &str = "kimi-web.color-scheme";
pub const STORAGE_KEY_HIDDEN_WORKSPACES: &str = "kimi-web.hidden-workspaces";
pub const STORAGE_KEY_HIDDEN_WORKSPACE_IDS: &str = "kimi-web.hidden-workspace-ids";
pub const STORAGE_KEY_COLLAPSED_WORKSPACES: &str = "kimi-web.collapsed-workspaces";
pub const STORAGE_KEY_WORKSPACE_ORDER: &str = "kimi-web.workspace-order";
pub const STORAGE_KEY_WORKSPACE_SORT: &str = "kimi-web.workspace-sort";
pub const STORAGE_KEY_WORKSPACE_RECENCY_FLOOR: &str = "kimi-web.workspace-recency-floor";
pub const STORAGE_KEY_PINNED_SESSIONS: &str = "kimi-web.pinned-sessions";
pub const STORAGE_KEY_PINNED_WORKSPACES: &str = "kimi-web.pinned-workspaces";
pub const STORAGE_KEY_PINNED_ORDER: &str = "kimi-web.pinned-order";
pub const STORAGE_KEY_PINNED_COLLAPSED: &str = "kimi-web.pinned-collapsed";
pub const STORAGE_KEY_SESSIONS_SECTION_COLLAPSED: &str = "kimi-web.sessions-section-collapsed";
pub const STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE: &str = "kimi-web.pinned-session-display-mode";
pub const STORAGE_KEY_WORKSPACE_NAME_OVERRIDES: &str = "kimi-web.workspace-name-overrides";
pub const STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID: &str = "kimi-web.workspace-name-overrides-by-id";
pub const STORAGE_KEY_NOTIFY_ENABLED: &str = "kimi-web.notify-enabled";
pub const STORAGE_KEY_NOTIFY_SOUND: &str = "kimi-web.notify-sound";
pub const STORAGE_KEY_INPUT_HISTORY: &str = "kimi-web.input-history";
pub const STORAGE_KEY_LOCALE: &str = "kimi-web.locale";
pub const STORAGE_KEY_CLIENT_ID: &str = "kimi-web.client-id";
pub const STORAGE_KEY_DEBUG: &str = "kimi-web.debug";
pub const STORAGE_KEY_DEBUG_CONTEXT_HIDDEN: &str = "kimi-web.debug-context-hidden";
pub const STORAGE_KEY_OPEN_IN_DEFAULT_TARGET: &str = "kimi-web.open-in.default-target";
pub const STORAGE_KEY_OPEN_IN_LAST_TARGET: &str = "kimi-web.open-in.last-target";
pub const STORAGE_KEY_SIDEBAR_COLLAPSED: &str = "kimi-web.sidebar-collapsed";
pub const STORAGE_KEY_SIDEBAR_WIDTH: &str = "kimi-web.sidebar-width";
pub const STORAGE_KEY_SIDEBAR_VIEW_MODE: &str = "kimi-web.sidebar-view-mode";
pub const STORAGE_KEY_MOBILE_SWITCHER_VIEW_MODE: &str = "kimi-web.mobile-switcher-view-mode";
pub const STORAGE_KEY_DIFF_VIEW_MODE: &str = "kimi-web.diff-view-mode";
pub const STORAGE_KEY_SIDEBAR_PINNED_HEIGHT: &str = "kimi-web.sidebar-pinned-height";
pub const STORAGE_KEY_SHORTCUT_OVERRIDES: &str = "kimi-web.shortcut-overrides";
pub const STORAGE_KEY_DOCK_ICON_CHOICE: &str = "kimi-web.dock-icon-choice";
pub const STORAGE_KEY_UPDATE_SKIPPED_VERSION: &str = "kimi-web.update-skipped-version";
pub const STORAGE_KEY_CANARY_SKIPPED_VERSION: &str = "kimi-web.canary-skipped-version";
pub const STORAGE_KEY_PLAN_MODE: &str = "kimi-web.plan-mode";
pub const STORAGE_KEY_CODE_FONT: &str = "kimi-web.code-font";
pub const STORAGE_KEY_CONTENT_ALIGN: &str = "kimi-web.content-align";
pub const STORAGE_KEY_THEME: &str = "kimi-web.theme";
pub const STORAGE_KEY_THINKING: &str = "kimi-web.thinking";
pub const STORAGE_KEY_ACCENT: &str = "kimi-web.accent";
pub const STORAGE_KEY_NOTIFY_ON_COMPLETE: &str = "kimi-web.notify-on-complete";
pub const STORAGE_KEY_NOTIFY_ON_QUESTION: &str = "kimi-web.notify-on-question";
pub const STORAGE_KEY_NOTIFY_ON_APPROVAL: &str = "kimi-web.notify-on-approval";
pub const STORAGE_KEY_SOUND_ON_COMPLETE: &str = "kimi-web.sound-on-complete";
pub const STORAGE_KEY_SESSION_INFO_PANEL: &str = "kimi-web.session-info-panel";
pub const STORAGE_KEY_SESSION_INFO_BESIDE_PANEL: &str = "kimi-web.session-info-beside-panel";
pub const STORAGE_KEY_CONTEXT_INSPECTOR: &str = "kimi-web.context-inspector";
pub const STORAGE_KEY_BROWSER_TAB_TITLE: &str = "kimi-web.browser-tab-title";
pub const STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE: &str = "kimi-web.worktree-source-by-workspace";
pub const STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE: &str = "kimi-web.worktree-use-remote-by-workspace";
pub const STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL: &str = "kimi-web.worktree-disk-reminded-level";
pub const STORAGE_KEY_SESSION_MENTIONS: &str = "kimi-web.session-mentions";
pub const STORAGE_KEY_SIDEBAR_MULTI_TAB: &str = "kimi-web.sidebar-multi-tab";
pub const STORAGE_KEY_FEEDBACK_CONTACT_BY_ACCOUNT: &str = "kimi-web.feedback-contact-by-account";

pub const UI_PREFERENCES_IMPORT_VERSION: i64 = 2;

pub const STORAGE_KEYS: &[(&str, &str)] = &[
    ("permission", STORAGE_KEY_PERMISSION),
    ("permissionBySession", STORAGE_KEY_PERMISSION_BY_SESSION),
    ("permissionExplicit", STORAGE_KEY_PERMISSION_EXPLICIT),
    ("permissionStickyAt", STORAGE_KEY_PERMISSION_STICKY_AT),
    ("permissionDaemonDefault", STORAGE_KEY_PERMISSION_DAEMON_DEFAULT),
    ("activeWorkspace", STORAGE_KEY_ACTIVE_WORKSPACE),
    ("planArmed", STORAGE_KEY_PLAN_ARMED),
    ("swarmMode", STORAGE_KEY_SWARM_MODE),
    ("towerMode", STORAGE_KEY_TOWER_MODE),
    ("goalMode", STORAGE_KEY_GOAL_MODE),
    ("fontScale", STORAGE_KEY_FONT_SCALE),
    ("fontPrefs", STORAGE_KEY_FONT_PREFS),
    ("recentModels", STORAGE_KEY_RECENT_MODELS),
    ("recentEmojis", STORAGE_KEY_RECENT_EMOJIS),
    ("runningSendMode", STORAGE_KEY_RUNNING_SEND_MODE),
    ("runningSendSteerTipSeen", STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN),
    ("unread", STORAGE_KEY_UNREAD),
    ("manualUnread", STORAGE_KEY_MANUAL_UNREAD),
    ("onboarded", STORAGE_KEY_ONBOARDED),
    ("cliSessionImportNoticeDismissed", STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED),
    ("colorScheme", STORAGE_KEY_COLOR_SCHEME),
    ("hiddenWorkspaces", STORAGE_KEY_HIDDEN_WORKSPACES),
    ("hiddenWorkspaceIds", STORAGE_KEY_HIDDEN_WORKSPACE_IDS),
    ("collapsedWorkspaces", STORAGE_KEY_COLLAPSED_WORKSPACES),
    ("workspaceOrder", STORAGE_KEY_WORKSPACE_ORDER),
    ("workspaceSort", STORAGE_KEY_WORKSPACE_SORT),
    ("workspaceRecencyFloor", STORAGE_KEY_WORKSPACE_RECENCY_FLOOR),
    ("pinnedSessions", STORAGE_KEY_PINNED_SESSIONS),
    ("pinnedWorkspaces", STORAGE_KEY_PINNED_WORKSPACES),
    ("pinnedOrder", STORAGE_KEY_PINNED_ORDER),
    ("pinnedCollapsed", STORAGE_KEY_PINNED_COLLAPSED),
    ("sessionsSectionCollapsed", STORAGE_KEY_SESSIONS_SECTION_COLLAPSED),
    ("pinnedSessionDisplayMode", STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE),
    ("workspaceNameOverrides", STORAGE_KEY_WORKSPACE_NAME_OVERRIDES),
    ("workspaceNameOverridesById", STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID),
    ("notifyEnabled", STORAGE_KEY_NOTIFY_ENABLED),
    ("notifySound", STORAGE_KEY_NOTIFY_SOUND),
    ("inputHistory", STORAGE_KEY_INPUT_HISTORY),
    ("locale", STORAGE_KEY_LOCALE),
    ("clientId", STORAGE_KEY_CLIENT_ID),
    ("debug", STORAGE_KEY_DEBUG),
    ("debugContextHidden", STORAGE_KEY_DEBUG_CONTEXT_HIDDEN),
    ("openInDefaultTarget", STORAGE_KEY_OPEN_IN_DEFAULT_TARGET),
    ("openInLastTarget", STORAGE_KEY_OPEN_IN_LAST_TARGET),
    ("sidebarCollapsed", STORAGE_KEY_SIDEBAR_COLLAPSED),
    ("sidebarWidth", STORAGE_KEY_SIDEBAR_WIDTH),
    ("sidebarViewMode", STORAGE_KEY_SIDEBAR_VIEW_MODE),
    ("mobileSwitcherViewMode", STORAGE_KEY_MOBILE_SWITCHER_VIEW_MODE),
    ("diffViewMode", STORAGE_KEY_DIFF_VIEW_MODE),
    ("sidebarPinnedHeight", STORAGE_KEY_SIDEBAR_PINNED_HEIGHT),
    ("shortcutOverrides", STORAGE_KEY_SHORTCUT_OVERRIDES),
    ("dockIconChoice", STORAGE_KEY_DOCK_ICON_CHOICE),
    ("updateSkippedVersion", STORAGE_KEY_UPDATE_SKIPPED_VERSION),
    ("canarySkippedVersion", STORAGE_KEY_CANARY_SKIPPED_VERSION),
    ("planMode", STORAGE_KEY_PLAN_MODE),
    ("codeFont", STORAGE_KEY_CODE_FONT),
    ("contentAlign", STORAGE_KEY_CONTENT_ALIGN),
    ("theme", STORAGE_KEY_THEME),
    ("thinking", STORAGE_KEY_THINKING),
    ("accent", STORAGE_KEY_ACCENT),
    ("notifyOnComplete", STORAGE_KEY_NOTIFY_ON_COMPLETE),
    ("notifyOnQuestion", STORAGE_KEY_NOTIFY_ON_QUESTION),
    ("notifyOnApproval", STORAGE_KEY_NOTIFY_ON_APPROVAL),
    ("soundOnComplete", STORAGE_KEY_SOUND_ON_COMPLETE),
    ("sessionInfoPanel", STORAGE_KEY_SESSION_INFO_PANEL),
    ("sessionInfoBesidePanel", STORAGE_KEY_SESSION_INFO_BESIDE_PANEL),
    ("contextInspector", STORAGE_KEY_CONTEXT_INSPECTOR),
    ("browserTabTitle", STORAGE_KEY_BROWSER_TAB_TITLE),
    ("worktreeSourceByWorkspace", STORAGE_KEY_WORKTREE_SOURCE_BY_WORKSPACE),
    ("worktreeUseRemoteByWorkspace", STORAGE_KEY_WORKTREE_USE_REMOTE_BY_WORKSPACE),
    ("worktreeDiskRemindedLevel", STORAGE_KEY_WORKTREE_DISK_REMINDED_LEVEL),
    ("sessionMentions", STORAGE_KEY_SESSION_MENTIONS),
    ("sidebarMultiTab", STORAGE_KEY_SIDEBAR_MULTI_TAB),
    ("feedbackContactByAccount", STORAGE_KEY_FEEDBACK_CONTACT_BY_ACCOUNT),
];

pub fn storage_key(name: &str) -> Option<&'static str> {
    STORAGE_KEYS.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinnedSessionDisplayMode {
    Compact,
    Workspace,
}

impl PinnedSessionDisplayMode {
    pub fn as_str(self) -> &'static str {
        match self {
            PinnedSessionDisplayMode::Compact => "compact",
            PinnedSessionDisplayMode::Workspace => "workspace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarViewMode {
    Flat,
    Grouped,
}

impl SidebarViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SidebarViewMode::Flat => "flat",
            SidebarViewMode::Grouped => "grouped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffViewMode {
    List,
    Tree,
}

impl DiffViewMode {
    pub fn as_str(self) -> &'static str {
        match self {
            DiffViewMode::List => "list",
            DiffViewMode::Tree => "tree",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunningSendMode {
    Steer,
    Queue,
}

impl RunningSendMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RunningSendMode::Steer => "steer",
            RunningSendMode::Queue => "queue",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegacyKind {
    Json,
    String,
    BoolString,
}

fn is_v2_ui_preference_key(key: &str) -> bool {
    matches!(
        key,
        super::ui_preferences::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS
            | super::ui_preferences::UI_PREF_KEY_MODELS_RECENT_IDS
            | super::ui_preferences::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE
            | super::ui_preferences::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED
    )
}

fn read_legacy_raw(storage: &dyn StringStorage, legacy_key: &str, kind: LegacyKind) -> Option<Value> {
    match kind {
        LegacyKind::Json => safe_get_json(storage, legacy_key),
        LegacyKind::String => safe_get_string(storage, legacy_key).map(Value::String),
        LegacyKind::BoolString => {
            let raw = safe_get_string(storage, legacy_key)?;
            match raw.as_str() {
                "1" => Some(Value::Bool(true)),
                "0" => Some(Value::Bool(false)),
                _ => None,
            }
        }
    }
}

fn read_pref_decoded<T>(
    storage: &dyn StringStorage,
    ui: Option<&UiPrefSync>,
    key: &str,
    legacy_key: &str,
    kind: LegacyKind,
    decode: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    if let Some(ui) = ui.filter(|ui| ui.server_mode) {
        if let Some(value) = ui.value(key) {
            return decode(value);
        }
        if is_v2_ui_preference_key(key) && !ui.imported {
            return read_legacy_raw(storage, legacy_key, kind).and_then(|value| decode(&value));
        }
        return None;
    }
    read_legacy_raw(storage, legacy_key, kind).and_then(|value| decode(&value))
}

fn write_legacy_preference(
    storage: &mut dyn StringStorage,
    legacy_key: &str,
    kind: LegacyKind,
    value: Option<&Value>,
) {
    match value {
        None => safe_remove(storage, legacy_key),
        Some(value) => match kind {
            LegacyKind::Json => safe_set_json(storage, legacy_key, value),
            LegacyKind::String => {
                let text = match value {
                    Value::String(text) => text.clone(),
                    Value::Bool(flag) => flag.to_string(),
                    Value::Number(number) => number.to_string(),
                    other => other.to_string(),
                };
                safe_set_string(storage, legacy_key, &text);
            }
            LegacyKind::BoolString => {
                if let Some(flag) = value.as_bool() {
                    safe_set_string(storage, legacy_key, if flag { "1" } else { "0" });
                }
            }
        },
    }
}

fn write_pref_value(
    storage: &mut dyn StringStorage,
    ui: Option<&mut UiPrefSync>,
    key: &str,
    legacy_key: &str,
    kind: LegacyKind,
    value: Option<&Value>,
) {
    let mut wrote_server = false;
    if let Some(ui) = ui {
        if value.is_some() {
            let queued = ui.write(key, value.cloned());
            wrote_server = queued && ui.server_mode;
        } else if ui.server_mode {
            let queued = ui.write(key, None);
            wrote_server = queued;
        }
    }
    if !wrote_server {
        write_legacy_preference(storage, legacy_key, kind, value);
    }
}

fn decode_string_list(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    Some(items.iter().filter_map(Value::as_str).map(str::to_string).collect())
}

fn decode_pinned_order(value: &Value) -> Option<Vec<String>> {
    decode_string_list(value).map(|keys| {
        keys.into_iter()
            .filter(|key| key.starts_with("ws:") || key.starts_with("session:"))
            .collect()
    })
}

fn decode_bool(value: &Value) -> Option<bool> {
    value.as_bool()
}

fn decode_workspace_sort(value: &Value) -> Option<WorkspaceSortMode> {
    match value.as_str()? {
        "manual" => Some(WorkspaceSortMode::Manual),
        "recent" => Some(WorkspaceSortMode::Recent),
        _ => None,
    }
}

fn decode_recency_floor(value: &Value) -> Option<BTreeMap<String, f64>> {
    let map = value.as_object()?;
    let mut out = BTreeMap::new();
    for (id, at) in map {
        if let Some(number) = at.as_f64().filter(|number| number.is_finite()) {
            out.insert(id.clone(), number);
        }
    }
    Some(out)
}

fn decode_choice<'a>(value: &'a Value, allowed: &[&str]) -> Option<&'a str> {
    let text = value.as_str()?;
    allowed.contains(&text).then_some(text)
}

fn pref_string_list(
    storage: &dyn StringStorage,
    ui: Option<&UiPrefSync>,
    key: &str,
    legacy_key: &str,
    legacy: LegacyKind,
    pinned_order: bool,
) -> Option<Vec<String>> {
    if pinned_order {
        read_pref_decoded(storage, ui, key, legacy_key, legacy, decode_pinned_order)
    } else {
        read_pref_decoded(storage, ui, key, legacy_key, legacy, decode_string_list)
    }
}

fn save_string_list(
    storage: &mut dyn StringStorage,
    ui: Option<&mut UiPrefSync>,
    key: &str,
    legacy_key: &str,
    legacy: LegacyKind,
    ids: &[String],
) {
    let value = Value::Array(ids.iter().cloned().map(Value::String).collect());
    write_pref_value(storage, ui, key, legacy_key, legacy, Some(&value));
}

pub fn load_collapsed_workspaces(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(
        storage,
        ui,
        super::ui_preferences::UI_PREF_KEY_COLLAPSED_WORKSPACES,
        STORAGE_KEY_COLLAPSED_WORKSPACES,
        LegacyKind::Json,
        false,
    )
    .unwrap_or_default()
}

pub fn save_collapsed_workspaces(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_COLLAPSED_WORKSPACES, STORAGE_KEY_COLLAPSED_WORKSPACES, LegacyKind::Json, ids);
}

pub fn load_pinned_collapsed(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> bool {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_COLLAPSED, STORAGE_KEY_PINNED_COLLAPSED, LegacyKind::Json, decode_bool).unwrap_or(false)
}

pub fn save_pinned_collapsed(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, collapsed: bool) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_COLLAPSED, STORAGE_KEY_PINNED_COLLAPSED, LegacyKind::Json, Some(&Value::Bool(collapsed)));
}

pub fn load_sessions_section_collapsed(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> bool {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED, STORAGE_KEY_SESSIONS_SECTION_COLLAPSED, LegacyKind::Json, decode_bool).unwrap_or(false)
}

pub fn save_sessions_section_collapsed(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, collapsed: bool) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED, STORAGE_KEY_SESSIONS_SECTION_COLLAPSED, LegacyKind::Json, Some(&Value::Bool(collapsed)));
}

pub fn load_pinned_session_display_mode(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> PinnedSessionDisplayMode {
    match read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE, STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE, LegacyKind::String, |value| decode_choice(value, &["compact", "workspace"]).map(str::to_string)) {
        Some(mode) if mode == "workspace" => PinnedSessionDisplayMode::Workspace,
        _ => PinnedSessionDisplayMode::Compact,
    }
}

pub fn save_pinned_session_display_mode(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, mode: PinnedSessionDisplayMode) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE, STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE, LegacyKind::String, Some(&Value::String(mode.as_str().to_string())));
}

pub fn load_sidebar_view_mode(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> SidebarViewMode {
    match read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_VIEW_MODE, STORAGE_KEY_SIDEBAR_VIEW_MODE, LegacyKind::String, |value| decode_choice(value, &["flat", "grouped"]).map(str::to_string)) {
        Some(mode) if mode == "flat" => SidebarViewMode::Flat,
        _ => SidebarViewMode::Grouped,
    }
}

pub fn save_sidebar_view_mode(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, mode: SidebarViewMode) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_VIEW_MODE, STORAGE_KEY_SIDEBAR_VIEW_MODE, LegacyKind::String, Some(&Value::String(mode.as_str().to_string())));
}

pub fn load_mobile_switcher_view_mode(storage: &dyn StringStorage) -> SidebarViewMode {
    if safe_get_string(storage, STORAGE_KEY_MOBILE_SWITCHER_VIEW_MODE).as_deref() == Some("grouped") {
        SidebarViewMode::Grouped
    } else {
        SidebarViewMode::Flat
    }
}

pub fn save_mobile_switcher_view_mode(storage: &mut dyn StringStorage, mode: SidebarViewMode) {
    safe_set_string(storage, STORAGE_KEY_MOBILE_SWITCHER_VIEW_MODE, mode.as_str());
}

pub fn load_diff_view_mode(storage: &dyn StringStorage) -> DiffViewMode {
    if safe_get_string(storage, STORAGE_KEY_DIFF_VIEW_MODE).as_deref() == Some("tree") {
        DiffViewMode::Tree
    } else {
        DiffViewMode::List
    }
}

pub fn save_diff_view_mode(storage: &mut dyn StringStorage, mode: DiffViewMode) {
    safe_set_string(storage, STORAGE_KEY_DIFF_VIEW_MODE, mode.as_str());
}

pub fn load_session_info_panel_enabled(storage: &dyn StringStorage) -> bool {
    safe_get_json(storage, STORAGE_KEY_SESSION_INFO_PANEL) != Some(Value::Bool(false))
}

pub fn save_session_info_panel_enabled(storage: &mut dyn StringStorage, enabled: bool) {
    safe_set_json(storage, STORAGE_KEY_SESSION_INFO_PANEL, &Value::Bool(enabled));
}

pub fn load_session_info_beside_panel(storage: &dyn StringStorage) -> bool {
    safe_get_json(storage, STORAGE_KEY_SESSION_INFO_BESIDE_PANEL) == Some(Value::Bool(true))
}

pub fn save_session_info_beside_panel(storage: &mut dyn StringStorage, beside: bool) {
    safe_set_json(storage, STORAGE_KEY_SESSION_INFO_BESIDE_PANEL, &Value::Bool(beside));
}

pub fn load_browser_tab_title_segments(storage: &dyn StringStorage) -> Vec<BrowserTabTitleSegment> {
    match safe_get_json(storage, STORAGE_KEY_BROWSER_TAB_TITLE) {
        Some(parsed) => normalize_browser_tab_title_segments(Some(&parsed)),
        None => default_browser_tab_title_segments(),
    }
}

pub fn save_browser_tab_title_segments(storage: &mut dyn StringStorage, segments: &[BrowserTabTitleSegment]) {
    let value = Value::Array(
        segments
            .iter()
            .map(|segment| {
                serde_json::json!({
                    "id": match segment.id { BrowserTabTitleToken::Workspace => "workspace", BrowserTabTitleToken::Session => "session" },
                    "enabled": segment.enabled,
                })
            })
            .collect(),
    );
    let normalized = normalize_browser_tab_title_segments(Some(&value));
    let normalized_value = Value::Array(
        normalized
            .iter()
            .map(|segment| {
                serde_json::json!({
                    "id": match segment.id { BrowserTabTitleToken::Workspace => "workspace", BrowserTabTitleToken::Session => "session" },
                    "enabled": segment.enabled,
                })
            })
            .collect(),
    );
    safe_set_json(storage, STORAGE_KEY_BROWSER_TAB_TITLE, &normalized_value);
}

pub fn load_workspace_order(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_workspace_order(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, LegacyKind::Json, ids);
}

pub fn load_workspace_sort(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> WorkspaceSortMode {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_SORT, STORAGE_KEY_WORKSPACE_SORT, LegacyKind::String, decode_workspace_sort).unwrap_or(WorkspaceSortMode::Manual)
}

pub fn save_workspace_sort(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, mode: WorkspaceSortMode) {
    let text = match mode { WorkspaceSortMode::Manual => "manual", WorkspaceSortMode::Recent => "recent" };
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_SORT, STORAGE_KEY_WORKSPACE_SORT, LegacyKind::String, Some(&Value::String(text.to_string())));
}

pub fn load_workspace_recency_floor(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> BTreeMap<String, f64> {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, STORAGE_KEY_WORKSPACE_RECENCY_FLOOR, LegacyKind::Json, decode_recency_floor).unwrap_or_default()
}

pub fn save_workspace_recency_floor(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, floor: &BTreeMap<String, f64>) {
    let value = Value::Object(floor.iter().map(|(k, v)| (k.clone(), serde_json::json!(v))).collect());
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, STORAGE_KEY_WORKSPACE_RECENCY_FLOOR, LegacyKind::Json, Some(&value));
}

pub fn load_active_workspace(storage: &dyn StringStorage) -> Option<String> {
    safe_get_string(storage, STORAGE_KEY_ACTIVE_WORKSPACE)
}

pub fn save_active_workspace(storage: &mut dyn StringStorage, id: &str) {
    safe_set_string(storage, STORAGE_KEY_ACTIVE_WORKSPACE, id);
}

pub fn load_hidden_workspace_ids(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, STORAGE_KEY_HIDDEN_WORKSPACE_IDS, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_hidden_workspace_ids(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, STORAGE_KEY_HIDDEN_WORKSPACE_IDS, LegacyKind::Json, ids);
}

pub fn load_pinned_sessions(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_SESSIONS, STORAGE_KEY_PINNED_SESSIONS, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_pinned_sessions(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_SESSIONS, STORAGE_KEY_PINNED_SESSIONS, LegacyKind::Json, ids);
}

pub fn load_pinned_workspaces(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_pinned_workspaces(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, LegacyKind::Json, ids);
}

pub fn load_pinned_order(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_ORDER, STORAGE_KEY_PINNED_ORDER, LegacyKind::Json, true).unwrap_or_default()
}

pub fn save_pinned_order(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, keys: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_PINNED_ORDER, STORAGE_KEY_PINNED_ORDER, LegacyKind::Json, keys);
}

pub fn load_onboarded(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> bool {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_ONBOARDING_COMPLETED, STORAGE_KEY_ONBOARDED, LegacyKind::BoolString, decode_bool).unwrap_or(false)
}

pub fn save_onboarded(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, done: bool) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_ONBOARDING_COMPLETED, STORAGE_KEY_ONBOARDED, LegacyKind::BoolString, Some(&Value::Bool(done)));
}

pub fn load_recent_emojis(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS, STORAGE_KEY_RECENT_EMOJIS, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_recent_emojis(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, emojis: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS, STORAGE_KEY_RECENT_EMOJIS, LegacyKind::Json, emojis);
}

pub fn load_recent_models(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> Vec<String> {
    pref_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_MODELS_RECENT_IDS, STORAGE_KEY_RECENT_MODELS, LegacyKind::Json, false).unwrap_or_default()
}

pub fn save_recent_models(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, ids: &[String]) {
    save_string_list(storage, ui, super::ui_preferences::UI_PREF_KEY_MODELS_RECENT_IDS, STORAGE_KEY_RECENT_MODELS, LegacyKind::Json, ids);
}

pub fn load_running_send_mode(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> RunningSendMode {
    let mode = read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, STORAGE_KEY_RUNNING_SEND_MODE, LegacyKind::String, |value| decode_choice(value, &["steer", "queue"]).map(str::to_string));
    if mode.as_deref() == Some("queue") {
        RunningSendMode::Queue
    } else {
        RunningSendMode::Steer
    }
}

pub fn save_running_send_mode(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, mode: RunningSendMode) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, STORAGE_KEY_RUNNING_SEND_MODE, LegacyKind::String, Some(&Value::String(mode.as_str().to_string())));
}

pub fn load_running_send_steer_tip_seen(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> bool {
    let seen = read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED, STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN, LegacyKind::BoolString, decode_bool).unwrap_or(false);
    if seen {
        return true;
    }
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, STORAGE_KEY_RUNNING_SEND_MODE, LegacyKind::String, |value| decode_choice(value, &["steer", "queue"]).map(str::to_string)).is_some()
}

pub fn save_running_send_steer_tip_seen(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, seen: bool) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED, STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN, LegacyKind::BoolString, Some(&Value::Bool(seen)));
}

pub fn load_cli_session_import_notice_dismissed(storage: &dyn StringStorage, ui: Option<&UiPrefSync>) -> bool {
    read_pref_decoded(storage, ui, super::ui_preferences::UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, LegacyKind::BoolString, decode_bool).unwrap_or(false)
}

pub fn save_cli_session_import_notice_dismissed(storage: &mut dyn StringStorage, ui: Option<&mut UiPrefSync>, done: bool) {
    write_pref_value(storage, ui, super::ui_preferences::UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, LegacyKind::BoolString, Some(&Value::Bool(done)));
}

pub fn load_unread(storage: &dyn StringStorage, key: &str) -> BTreeMap<String, bool> {
    let Some(raw) = safe_get_string(storage, key) else { return BTreeMap::new() };
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else { return BTreeMap::new() };
    map.into_iter().filter_map(|(id, value)| (value == Value::Bool(true)).then_some((id, true))).collect()
}

pub fn save_unread(storage: &mut dyn StringStorage, key: &str, changes: &BTreeMap<String, bool>) {
    let mut merged = load_unread(storage, key);
    for (id, value) in changes {
        if *value {
            merged.insert(id.clone(), true);
        } else {
            merged.remove(id);
        }
    }
    let obj: serde_json::Map<String, Value> = merged.into_iter().map(|(id, _)| (id, Value::Bool(true))).collect();
    safe_set_string(storage, key, &Value::Object(obj).to_string());
}

pub fn load_workspace_name_overrides_by_id(storage: &dyn StringStorage) -> BTreeMap<String, String> {
    let Some(Value::Object(parsed)) = safe_get_json(storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID) else {
        return BTreeMap::new();
    };
    parsed.into_iter().filter_map(|(id, name)| name.as_str().map(|text| (id, text.to_string()))).collect()
}

pub fn save_workspace_name_overrides_by_id(storage: &mut dyn StringStorage, overrides: &BTreeMap<String, String>) {
    let obj: serde_json::Map<String, Value> = overrides.iter().map(|(id, name)| (id.clone(), Value::String(name.clone()))).collect();
    safe_set_json(storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES_BY_ID, &Value::Object(obj));
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceLocalOverridesMigration {
    pub hidden_workspace_ids: Vec<String>,
    pub name_overrides: BTreeMap<String, String>,
}

pub fn migrate_workspace_local_overrides(
    storage: &mut dyn StringStorage,
    mut ui: Option<&mut UiPrefSync>,
    workspaces: &[(String, String)],
) -> Option<WorkspaceLocalOverridesMigration> {
    let legacy_hidden = safe_get_json(storage, STORAGE_KEY_HIDDEN_WORKSPACES);
    let legacy_overrides = safe_get_json(storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES);
    if legacy_hidden.is_none() && legacy_overrides.is_none() {
        return None;
    }
    let mut id_by_root_key: BTreeMap<String, String> = BTreeMap::new();
    for (id, root) in workspaces {
        id_by_root_key.entry(workspaceRootKey(root)).or_insert_with(|| id.clone());
    }
    let mut hidden = load_hidden_workspace_ids(storage, ui.as_deref());
    if let Some(legacy_hidden) = legacy_hidden {
        if let Some(items) = legacy_hidden.as_array() {
            let mapped: Vec<String> = items
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|root| id_by_root_key.get(&workspaceRootKey(root)).cloned())
                .collect();
            if !mapped.is_empty() {
                let mut merged: Vec<String> = hidden.clone();
                for id in mapped {
                    if !merged.contains(&id) {
                        merged.push(id);
                    }
                }
                hidden = merged;
            }
        }
        safe_remove(storage, STORAGE_KEY_HIDDEN_WORKSPACES);
        save_hidden_workspace_ids(storage, ui.as_deref_mut(), &hidden);
    }
    let mut overrides = load_workspace_name_overrides_by_id(storage);
    if let Some(legacy_overrides) = legacy_overrides {
        if let Some(map) = legacy_overrides.as_object() {
            let mut changed = false;
            let mut next = overrides.clone();
            for (root, name) in map {
                let Some(name) = name.as_str() else { continue };
                let Some(id) = id_by_root_key.get(&workspaceRootKey(root)) else { continue };
                next.insert(id.clone(), name.to_string());
                changed = true;
            }
            if changed {
                overrides = next;
            }
        }
        safe_remove(storage, STORAGE_KEY_WORKSPACE_NAME_OVERRIDES);
        save_workspace_name_overrides_by_id(storage, &overrides);
    }
    Some(WorkspaceLocalOverridesMigration { hidden_workspace_ids: hidden, name_overrides: overrides })
}

fn pref_decode_to_value(
    storage: &dyn StringStorage,
    ui: Option<&UiPrefSync>,
    key: &str,
    legacy_key: &str,
    kind: LegacyKind,
    decode: impl Fn(&Value) -> Option<Value>,
) -> Option<Value> {
    read_pref_decoded(storage, ui, key, legacy_key, kind, decode)
}

fn legacy_preference_entries(
    storage: &dyn StringStorage,
    ui: Option<&UiPrefSync>,
    only_keys: Option<&[&str]>,
) -> Vec<(String, Value)> {
    use super::ui_preferences as up;
    let mut out = Vec::new();
    let mut push = |key: &str, value: Option<Value>| {
        if let Some(only) = only_keys {
            if !only.contains(&key) {
                return;
            }
        }
        if let Some(value) = value {
            out.push((key.to_string(), value));
        }
    };
    let list_to_value = |items: Vec<String>| Value::Array(items.into_iter().map(Value::String).collect());
    push(up::UI_PREF_KEY_PINNED_SESSIONS, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_PINNED_SESSIONS, STORAGE_KEY_PINNED_SESSIONS, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_PINNED_WORKSPACES, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_PINNED_ORDER, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_PINNED_ORDER, STORAGE_KEY_PINNED_ORDER, LegacyKind::Json, |v| decode_pinned_order(v).map(list_to_value)));
    push(up::UI_PREF_KEY_WORKSPACE_ORDER, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_WORKSPACE_SORT, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_WORKSPACE_SORT, STORAGE_KEY_WORKSPACE_SORT, LegacyKind::String, |v| decode_workspace_sort(v).map(|m| Value::String(match m { WorkspaceSortMode::Manual => "manual".into(), WorkspaceSortMode::Recent => "recent".into() }))));
    push(up::UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, STORAGE_KEY_WORKSPACE_RECENCY_FLOOR, LegacyKind::Json, |v| decode_recency_floor(v).map(|m| Value::Object(m.into_iter().map(|(k, v)| (k, serde_json::json!(v))).collect()))));
    push(up::UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, STORAGE_KEY_HIDDEN_WORKSPACE_IDS, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_COLLAPSED_WORKSPACES, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_COLLAPSED_WORKSPACES, STORAGE_KEY_COLLAPSED_WORKSPACES, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_PINNED_COLLAPSED, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_PINNED_COLLAPSED, STORAGE_KEY_PINNED_COLLAPSED, LegacyKind::Json, |v| decode_bool(v).map(Value::Bool)));
    push(up::UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED, STORAGE_KEY_SESSIONS_SECTION_COLLAPSED, LegacyKind::Json, |v| decode_bool(v).map(Value::Bool)));
    push(up::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE, STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE, LegacyKind::String, |v| decode_choice(v, &["compact", "workspace"]).map(|s| Value::String(s.to_string()))));
    push(up::UI_PREF_KEY_VIEW_MODE, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_VIEW_MODE, STORAGE_KEY_SIDEBAR_VIEW_MODE, LegacyKind::String, |v| decode_choice(v, &["flat", "grouped"]).map(|s| Value::String(s.to_string()))));
    push(up::UI_PREF_KEY_ONBOARDING_COMPLETED, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_ONBOARDING_COMPLETED, STORAGE_KEY_ONBOARDED, LegacyKind::BoolString, |v| decode_bool(v).map(Value::Bool)));
    push(up::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS, STORAGE_KEY_RECENT_EMOJIS, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_MODELS_RECENT_IDS, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_MODELS_RECENT_IDS, STORAGE_KEY_RECENT_MODELS, LegacyKind::Json, |v| decode_string_list(v).map(list_to_value)));
    push(up::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, STORAGE_KEY_RUNNING_SEND_MODE, LegacyKind::String, |v| decode_choice(v, &["steer", "queue"]).map(|s| Value::String(s.to_string()))));
    push(up::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED, STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN, LegacyKind::BoolString, |v| decode_bool(v).map(Value::Bool)));
    push(up::UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, pref_decode_to_value(storage, ui, up::UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, LegacyKind::BoolString, |v| decode_bool(v).map(Value::Bool)));
    out
}

pub fn legacy_ui_preference_values(storage: &dyn StringStorage, ui: Option<&UiPrefSync>, only_keys: Option<&[&str]>) -> serde_json::Map<String, Value> {
    legacy_preference_entries(storage, ui, only_keys).into_iter().collect()
}

/// Mirrors the module-level `uiPreferences.onChange` listener: when the server
/// cache reports changed keys, rewrite their legacy storage entries.
pub fn sync_changed_ui_preferences(
    storage: &mut dyn StringStorage,
    ui: &UiPrefSync,
    changed_keys: &[String],
) {
    use super::ui_preferences as up;
    if !ui.server_mode {
        return;
    }
    let legacy_pairs: &[(&str, &str, LegacyKind)] = &[
        (up::UI_PREF_KEY_PINNED_SESSIONS, STORAGE_KEY_PINNED_SESSIONS, LegacyKind::Json),
        (up::UI_PREF_KEY_PINNED_WORKSPACES, STORAGE_KEY_PINNED_WORKSPACES, LegacyKind::Json),
        (up::UI_PREF_KEY_PINNED_ORDER, STORAGE_KEY_PINNED_ORDER, LegacyKind::Json),
        (up::UI_PREF_KEY_WORKSPACE_ORDER, STORAGE_KEY_WORKSPACE_ORDER, LegacyKind::Json),
        (up::UI_PREF_KEY_WORKSPACE_SORT, STORAGE_KEY_WORKSPACE_SORT, LegacyKind::String),
        (up::UI_PREF_KEY_WORKSPACE_RECENCY_FLOOR, STORAGE_KEY_WORKSPACE_RECENCY_FLOOR, LegacyKind::Json),
        (up::UI_PREF_KEY_HIDDEN_WORKSPACE_IDS, STORAGE_KEY_HIDDEN_WORKSPACE_IDS, LegacyKind::Json),
        (up::UI_PREF_KEY_COLLAPSED_WORKSPACES, STORAGE_KEY_COLLAPSED_WORKSPACES, LegacyKind::Json),
        (up::UI_PREF_KEY_PINNED_COLLAPSED, STORAGE_KEY_PINNED_COLLAPSED, LegacyKind::Json),
        (up::UI_PREF_KEY_SESSIONS_SECTION_COLLAPSED, STORAGE_KEY_SESSIONS_SECTION_COLLAPSED, LegacyKind::Json),
        (up::UI_PREF_KEY_PINNED_SESSION_DISPLAY_MODE, STORAGE_KEY_PINNED_SESSION_DISPLAY_MODE, LegacyKind::String),
        (up::UI_PREF_KEY_VIEW_MODE, STORAGE_KEY_SIDEBAR_VIEW_MODE, LegacyKind::String),
        (up::UI_PREF_KEY_ONBOARDING_COMPLETED, STORAGE_KEY_ONBOARDED, LegacyKind::BoolString),
        (up::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS, STORAGE_KEY_RECENT_EMOJIS, LegacyKind::Json),
        (up::UI_PREF_KEY_MODELS_RECENT_IDS, STORAGE_KEY_RECENT_MODELS, LegacyKind::Json),
        (up::UI_PREF_KEY_COMPOSER_RUNNING_SEND_MODE, STORAGE_KEY_RUNNING_SEND_MODE, LegacyKind::String),
        (up::UI_PREF_KEY_RUNNING_SEND_STEER_TIP_DISMISSED, STORAGE_KEY_RUNNING_SEND_STEER_TIP_SEEN, LegacyKind::BoolString),
        (up::UI_PREF_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, STORAGE_KEY_CLI_SESSION_IMPORT_NOTICE_DISMISSED, LegacyKind::BoolString),
    ];
    for (key, legacy_key, kind) in legacy_pairs {
        if !changed_keys.iter().any(|changed| changed == key) {
            continue;
        }
        let value = read_pref_decoded(storage, Some(ui), key, legacy_key, *kind, |v| {
            // normalize according to kind for writing legacy
            match kind {
                LegacyKind::Json => Some(v.clone()),
                LegacyKind::String | LegacyKind::BoolString => Some(v.clone()),
            }
        });
        write_legacy_preference(storage, legacy_key, *kind, value.as_ref());
    }
}

pub fn follow_ui_preferences(changed_keys: &[String], watched: &[&str], mut reload: impl FnMut()) -> bool {
    let hit = changed_keys.iter().any(|key| watched.contains(&key.as_str()));
    if hit {
        reload();
    }
    hit
}

#[cfg(test)]
mod storage_preference_tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Mem {
        data: HashMap<String, String>,
    }
    impl StringStorage for Mem {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.data.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.data.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.data.remove(key);
            Ok(())
        }
    }

    fn offline_ui() -> UiPrefSync {
        UiPrefSync {
            server_key: "k".into(),
            client_id: "c".into(),
            server_mode: false,
            revision: None,
            values: Default::default(),
            queued: Vec::new(),
            unconfirmed: Vec::new(),
            inflight: Default::default(),
            skipped: Default::default(),
            imported: false,
            persist: false,
        }
    }

    #[core::prelude::v1::test]
    fn legacy_round_trips_preferences() {
        let mut storage = Mem::default();
        assert!(load_onboarded(&storage, None) == false);
        save_onboarded(&mut storage, None, true);
        assert_eq!(storage.data.get(STORAGE_KEY_ONBOARDED).map(String::as_str), Some("1"));
        assert!(load_onboarded(&storage, None));

        save_workspace_sort(&mut storage, None, WorkspaceSortMode::Recent);
        assert_eq!(load_workspace_sort(&storage, None), WorkspaceSortMode::Recent);
        save_sidebar_view_mode(&mut storage, None, SidebarViewMode::Flat);
        assert_eq!(load_sidebar_view_mode(&storage, None), SidebarViewMode::Flat);
        save_pinned_session_display_mode(&mut storage, None, PinnedSessionDisplayMode::Workspace);
        assert_eq!(load_pinned_session_display_mode(&storage, None), PinnedSessionDisplayMode::Workspace);
        save_pinned_sessions(&mut storage, None, &["s1".into(), "s2".into()]);
        assert_eq!(load_pinned_sessions(&storage, None), vec!["s1".to_string(), "s2".to_string()]);
        save_pinned_order(&mut storage, None, &["ws:a".into(), "bogus".into(), "session:b".into()]);
        assert_eq!(load_pinned_order(&storage, None), vec!["ws:a".to_string(), "session:b".to_string()]);
        let mut floor = BTreeMap::new();
        floor.insert("w1".to_string(), 12.5);
        save_workspace_recency_floor(&mut storage, None, &floor);
        assert_eq!(load_workspace_recency_floor(&storage, None), floor);
        save_running_send_mode(&mut storage, None, RunningSendMode::Queue);
        assert_eq!(load_running_send_mode(&storage, None), RunningSendMode::Queue);
        assert!(load_running_send_steer_tip_seen(&storage, None));
        save_running_send_steer_tip_seen(&mut storage, None, true);
        assert!(load_running_send_steer_tip_seen(&storage, None));
        save_cli_session_import_notice_dismissed(&mut storage, None, true);
        assert!(load_cli_session_import_notice_dismissed(&storage, None));
        save_recent_models(&mut storage, None, &["m1".into()]);
        assert_eq!(load_recent_models(&storage, None), vec!["m1".to_string()]);
        save_recent_emojis(&mut storage, None, &["😀".into()]);
        assert_eq!(load_recent_emojis(&storage, None), vec!["😀".to_string()]);
        save_active_workspace(&mut storage, "w1");
        assert_eq!(load_active_workspace(&storage).as_deref(), Some("w1"));
        save_mobile_switcher_view_mode(&mut storage, SidebarViewMode::Grouped);
        assert_eq!(load_mobile_switcher_view_mode(&storage), SidebarViewMode::Grouped);
        save_diff_view_mode(&mut storage, DiffViewMode::Tree);
        assert_eq!(load_diff_view_mode(&storage), DiffViewMode::Tree);
        assert!(load_session_info_panel_enabled(&storage));
        save_session_info_panel_enabled(&mut storage, false);
        assert!(!load_session_info_panel_enabled(&storage));
        assert!(!load_session_info_beside_panel(&storage));
        save_session_info_beside_panel(&mut storage, true);
        assert!(load_session_info_beside_panel(&storage));
        save_workspace_order(&mut storage, None, &["w2".into(), "w1".into()]);
        assert_eq!(load_workspace_order(&storage, None), vec!["w2".to_string(), "w1".to_string()]);
        save_hidden_workspace_ids(&mut storage, None, &["w3".into()]);
        assert_eq!(load_hidden_workspace_ids(&storage, None), vec!["w3".to_string()]);
    }

    #[core::prelude::v1::test]
    fn unread_browser_title_and_overrides() {
        let mut storage = Mem::default();
        let mut changes = BTreeMap::new();
        changes.insert("a".to_string(), true);
        save_unread(&mut storage, STORAGE_KEY_UNREAD, &changes);
        assert!(load_unread(&storage, STORAGE_KEY_UNREAD).contains_key("a"));
        let mut remove = BTreeMap::new();
        remove.insert("a".to_string(), false);
        save_unread(&mut storage, STORAGE_KEY_UNREAD, &remove);
        assert!(load_unread(&storage, STORAGE_KEY_UNREAD).is_empty());

        let segments = vec![
            BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: false },
        ];
        save_browser_tab_title_segments(&mut storage, &segments);
        assert_eq!(
            load_browser_tab_title_segments(&storage),
            vec![
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Session, enabled: false },
                BrowserTabTitleSegment { id: BrowserTabTitleToken::Workspace, enabled: true },
            ]
        );
        let mut overrides = BTreeMap::new();
        overrides.insert("w1".to_string(), "Name".to_string());
        save_workspace_name_overrides_by_id(&mut storage, &overrides);
        assert_eq!(load_workspace_name_overrides_by_id(&storage), overrides);
    }

    #[core::prelude::v1::test]
    fn migrates_legacy_workspace_overrides() {
        let mut storage = Mem::default();
        storage.data.insert(STORAGE_KEY_HIDDEN_WORKSPACES.into(), json!(["C:\\Repo\\"]).to_string());
        storage.data.insert(STORAGE_KEY_WORKSPACE_NAME_OVERRIDES.into(), json!({"C:/Repo/": "My Repo", "/missing": "X"}).to_string());
        let workspaces = vec![("w1".to_string(), "C:\\Repo\\".to_string())];
        let result = migrate_workspace_local_overrides(&mut storage, None, &workspaces).unwrap();
        assert_eq!(result.hidden_workspace_ids, vec!["w1".to_string()]);
        assert_eq!(result.name_overrides.get("w1").map(String::as_str), Some("My Repo"));
        assert!(!storage.data.contains_key(STORAGE_KEY_HIDDEN_WORKSPACES));
        assert!(!storage.data.contains_key(STORAGE_KEY_WORKSPACE_NAME_OVERRIDES));
        assert!(migrate_workspace_local_overrides(&mut storage, None, &workspaces).is_none());
    }

    #[core::prelude::v1::test]
    fn server_mode_reads_and_writes_ui_preferences() {
        let mut storage = Mem::default();
        let mut ui = offline_ui();
        ui.server_mode = true;
        ui.imported = true;
        ui.values.insert(super::super::ui_preferences::UI_PREF_KEY_VIEW_MODE.to_string(), Value::String("flat".into()));
        assert_eq!(load_sidebar_view_mode(&storage, Some(&ui)), SidebarViewMode::Flat);
        save_sidebar_view_mode(&mut storage, Some(&mut ui), SidebarViewMode::Grouped);
        assert_eq!(ui.value(super::super::ui_preferences::UI_PREF_KEY_VIEW_MODE), Some(&Value::String("grouped".into())));
        assert!(!storage.data.contains_key(STORAGE_KEY_SIDEBAR_VIEW_MODE));
    }

    #[core::prelude::v1::test]
    fn legacy_values_and_change_sync() {
        let mut storage = Mem::default();
        storage.data.insert(STORAGE_KEY_SIDEBAR_VIEW_MODE.into(), "flat".into());
        storage.data.insert(STORAGE_KEY_ONBOARDED.into(), "1".into());
        let values = legacy_ui_preference_values(&storage, None, None);
        assert_eq!(values.get(super::super::ui_preferences::UI_PREF_KEY_VIEW_MODE), Some(&json!("flat")));
        assert_eq!(values.get(super::super::ui_preferences::UI_PREF_KEY_ONBOARDING_COMPLETED), Some(&json!(true)));
        let filtered = legacy_ui_preference_values(&storage, None, Some(&[super::super::ui_preferences::UI_PREF_KEY_VIEW_MODE]));
        assert_eq!(filtered.len(), 1);

        let mut ui = offline_ui();
        ui.server_mode = true;
        let mut reloaded = 0;
        assert!(follow_ui_preferences(&["sidebar.view_mode".to_string()], &["sidebar.view_mode"], || reloaded += 1));
        assert_eq!(reloaded, 1);
        assert!(!follow_ui_preferences(&["other".to_string()], &["sidebar.view_mode"], || reloaded += 1));
        let mut changed = vec!["sidebar.view_mode".to_string()];
        ui.values.insert(super::super::ui_preferences::UI_PREF_KEY_VIEW_MODE.to_string(), json!("grouped"));
        sync_changed_ui_preferences(&mut storage, &ui, &changed);
        assert_eq!(storage.data.get(STORAGE_KEY_SIDEBAR_VIEW_MODE).map(String::as_str), Some("grouped"));
        changed.clear();
    }
}

pub fn decode_boolean(value: &Value) -> Option<bool> {
    value.as_bool()
}

pub fn decode_one_of<'a>(value: &Value, allowed: &[&'a str]) -> Option<&'a str> {
    let s = value.as_str()?;
    allowed.iter().copied().find(|candidate| *candidate == s)
}

pub fn binding(key: &str, legacy_key: &str, legacy_kind: &str) -> (&'static str, String, String) {
    let kind = if legacy_kind == "json" { "json" } else { "string" };
    (kind, key.to_string(), legacy_key.to_string())
}

pub fn read_legacy_preference(
    storage: &dyn StringStorage,
    legacy_key: &str,
    is_json: bool,
) -> Option<Value> {
    if is_json {
        safe_get_json(storage, legacy_key)
    } else {
        safe_get_string(storage, legacy_key).map(Value::String)
    }
}

pub fn read_preference(
    storage: &dyn StringStorage,
    ui: Option<&UiPrefSync>,
    key: &str,
    legacy_key: &str,
    is_json: bool,
) -> Option<Value> {
    if let Some(prefs) = ui {
        if prefs.server_mode {
            return prefs.value(key).cloned();
        }
    }
    read_legacy_preference(storage, legacy_key, is_json)
}

pub fn write_preference(
    storage: &mut dyn StringStorage,
    ui: Option<&mut UiPrefSync>,
    key: &str,
    legacy_key: &str,
    value: Value,
    is_json: bool,
) {
    if let Some(prefs) = ui {
        if prefs.server_mode {
            prefs.values.insert(key.to_string(), value);
            return;
        }
    }
    if is_json {
        safe_set_json(storage, legacy_key, &value);
    } else if let Some(s) = value.as_str() {
        safe_set_string(storage, legacy_key, s);
    } else {
        safe_set_string(storage, legacy_key, &value.to_string());
    }
}
