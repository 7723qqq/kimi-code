//! Port of `apps/desktop/src/renderer/composables/useShortcuts.ts` (229 lines).
//!
//! The TS composable is a module-level singleton: overrides are loaded from
//! localStorage into a reactive record, a reactive record tracks OS global
//! shortcut failures, a promise queue serializes global shortcut pushes, and a
//! deep watcher persists the overrides and re-pushes the menu and OS
//! accelerators. Rust keeps the same state machine in [`ShortcutsController`]:
//! the `kimiDesktop` members become injectable bridge traits, localStorage is
//! the existing `StringStorage` abstraction, and Vue's batched watcher becomes
//! one explicit flush per mutation plus [`ShortcutsController::initialize`]
//! for the immediate run that TS performs at module load.
//!
//! The composable imports keymap helpers the Rust keymap module does not port
//! yet (`matchBinding`, `bindingsEquivalent`, `effectiveBinding`,
//! `isValidBinding`, the reserved browser list, the action table). They are
//! implemented at the bottom of this file exactly per
//! `apps/desktop/src/renderer/lib/keymap.ts`, reusing the existing
//! `parse_binding` / `normalize_event_key` / `key_name_from_code` ports and
//! app-core's `bindingKeyNames` / `isApplePlatform`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use serde_json::Map;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useShortcuts.ts";
pub const TS_LINES: usize = 229;

pub const TS_FUNCTIONS: &[&str] = &["resolvedBinding", "resolvedBindingKeys", "shortcutTooltip", "setShortcutBinding", "resetShortcutBinding", "resetAllShortcutBindings", "isShortcutCustomized", "useShortcutOverrides", "setGlobalShortcutRecording", "matchShortcutAction", "terminalPassesChordToPty", "isTerminalCopyChord", "isTerminalClearChord"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ShortcutTooltip", "interface"),
    ("ShortcutOverrides", "type"),
    ("resolvedBinding", "function"),
    ("resolvedBindingKeys", "function"),
    ("shortcutTooltip", "function"),
    ("setShortcutBinding", "function"),
    ("resetShortcutBinding", "function"),
    ("resetAllShortcutBindings", "function"),
    ("isShortcutCustomized", "function"),
    ("useShortcutOverrides", "function"),
    ("setGlobalShortcutRecording", "function"),
    ("matchShortcutAction", "function"),
    ("terminalPassesChordToPty", "function"),
    ("isTerminalCopyChord", "function"),
    ("isTerminalClearChord", "function"),
];

/// `STORAGE_KEYS.shortcutOverrides` (`packages/app-core/src/lib/storage.ts`).
pub const STORAGE_KEY_SHORTCUT_OVERRIDES: &str = "kimi-web.shortcut-overrides";

/// `FOCUS_RETRY_THROTTLE_MS`.
pub const FOCUS_RETRY_THROTTLE_MS: i64 = 15_000;

pub type ShortcutActionId = &'static str;

/// `Record<string, string | null>`: `Value::String` is a binding and
/// `Value::Null` an explicit "no shortcut". A JSON map keeps the insertion
/// order the TS object has.
pub type ShortcutOverrides = Map<String, Value>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShortcutTooltip {
    pub text: String,
    pub keys: Vec<String>,
}

/// Host facts the composable reads from the browser globals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortcutsHostFacts {
    /// `isApplePlatform()`.
    pub apple: bool,
    /// `hasDesktopBridge()`.
    pub has_desktop_bridge: bool,
    /// `isMacosDesktop`.
    pub is_macos_desktop: bool,
    /// `typeof window !== 'undefined'`.
    pub window_defined: bool,
    /// `window.kimiDesktop?.isScreenshotSupported?.() === true`.
    pub screenshot_supported: bool,
}

impl Default for ShortcutsHostFacts {
    fn default() -> Self {
        Self {
            apple: isApplePlatform(),
            has_desktop_bridge: false,
            is_macos_desktop: cfg!(target_os = "macos"),
            window_defined: true,
            screenshot_supported: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Action table (`SHORTCUT_ACTIONS` from keymap.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutScope {
    Global,
    Composer,
    Conversation,
}

impl ShortcutScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Composer => "composer",
            Self::Conversation => "conversation",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutAction {
    pub id: ShortcutActionId,
    pub scope: ShortcutScope,
    pub labelKey: &'static str,
    pub descKey: &'static str,
    pub defaultBinding: Option<&'static str>,
    pub extraBindings: &'static [&'static str],
    pub requiresSession: bool,
}

/// `SHORTCUT_ACTION_IDS` (`apps/desktop/src/shared/action-ids.ts`).
pub const SHORTCUT_ACTION_IDS: &[&str] = &[
    "summonApp",
    "newSession",
    "closeSessionView",
    "searchSessions",
    "archiveSession",
    "toggleSideChat",
    "toggleSidebar",
    "toggleRightPanel",
    "openFolder",
    "openInDefaultApp",
    "openSettings",
    "toggleTerminal",
    "openDiffTab",
    "toggleFilesPanel",
    "nextPanelTab",
    "previousPanelTab",
    "sidebarTabOpen",
    "sidebarTabDone",
    "sidebarTabWorkspaces",
    "selectPrevSibling",
    "selectNextSibling",
    "navigateBack",
    "navigateForward",
    "captureScreenshot",
    "composer.send",
    "composer.newline",
];

/// `SHORTCUT_ACTION_DEFINITIONS[id]`: the platform-dependent defaults of
/// `navigateBack` / `navigateForward` are getters in the TS, resolved here
/// with the `apple` fact.
fn action_definition(id: ShortcutActionId, apple: bool) -> Option<ShortcutAction> {
    let base = |scope: ShortcutScope, labelKey: &'static str, descKey: &'static str, defaultBinding: Option<&'static str>| ShortcutAction {
        id,
        scope,
        labelKey,
        descKey,
        defaultBinding,
        extraBindings: &[],
        requiresSession: false,
    };
    let action = match id {
        "summonApp" => base(ShortcutScope::Global, "shortcuts.actions.summonApp.label", "shortcuts.actions.summonApp.desc", Some("shift+mod+space")),
        "newSession" => base(ShortcutScope::Global, "shortcuts.actions.newSession.label", "shortcuts.actions.newSession.desc", Some("mod+n")),
        "closeSessionView" => base(ShortcutScope::Global, "shortcuts.actions.closeSessionView.label", "shortcuts.actions.closeSessionView.desc", Some("mod+w")),
        "searchSessions" => base(ShortcutScope::Global, "shortcuts.actions.searchSessions.label", "shortcuts.actions.searchSessions.desc", Some("mod+k")),
        "archiveSession" => ShortcutAction { requiresSession: true, ..base(ShortcutScope::Global, "shortcuts.actions.archiveSession.label", "shortcuts.actions.archiveSession.desc", Some("alt+mod+a")) },
        "toggleSideChat" => ShortcutAction { requiresSession: true, ..base(ShortcutScope::Global, "shortcuts.actions.toggleSideChat.label", "shortcuts.actions.toggleSideChat.desc", Some("alt+mod+b")) },
        "toggleSidebar" => base(ShortcutScope::Global, "shortcuts.actions.toggleSidebar.label", "shortcuts.actions.toggleSidebar.desc", Some("mod+b")),
        "toggleRightPanel" => base(ShortcutScope::Global, "shortcuts.actions.toggleRightPanel.label", "shortcuts.actions.toggleRightPanel.desc", Some("shift+mod+b")),
        "openFolder" => base(ShortcutScope::Global, "shortcuts.actions.openFolder.label", "shortcuts.actions.openFolder.desc", Some("mod+o")),
        "openInDefaultApp" => ShortcutAction { requiresSession: true, ..base(ShortcutScope::Global, "shortcuts.actions.openInDefaultApp.label", "shortcuts.actions.openInDefaultApp.desc", Some("alt+mod+o")) },
        "openSettings" => base(ShortcutScope::Global, "shortcuts.actions.openSettings.label", "shortcuts.actions.openSettings.desc", Some("mod+,")),
        "toggleTerminal" => base(ShortcutScope::Global, "shortcuts.actions.toggleTerminal.label", "shortcuts.actions.toggleTerminal.desc", Some("ctrl+`")),
        "openDiffTab" => ShortcutAction { requiresSession: true, ..base(ShortcutScope::Global, "shortcuts.actions.openDiffTab.label", "shortcuts.actions.openDiffTab.desc", Some("ctrl+shift+g")) },
        "toggleFilesPanel" => base(ShortcutScope::Global, "shortcuts.actions.toggleFilesPanel.label", "shortcuts.actions.toggleFilesPanel.desc", Some("shift+mod+e")),
        "nextPanelTab" => base(ShortcutScope::Global, "shortcuts.actions.nextPanelTab.label", "shortcuts.actions.nextPanelTab.desc", Some("ctrl+tab")),
        "previousPanelTab" => base(ShortcutScope::Global, "shortcuts.actions.previousPanelTab.label", "shortcuts.actions.previousPanelTab.desc", Some("ctrl+shift+tab")),
        "sidebarTabOpen" => base(ShortcutScope::Global, "shortcuts.actions.sidebarTabOpen.label", "shortcuts.actions.sidebarTabOpen.desc", Some("shift+mod+o")),
        "sidebarTabDone" => base(ShortcutScope::Global, "shortcuts.actions.sidebarTabDone.label", "shortcuts.actions.sidebarTabDone.desc", Some("shift+mod+d")),
        "sidebarTabWorkspaces" => base(ShortcutScope::Global, "shortcuts.actions.sidebarTabWorkspaces.label", "shortcuts.actions.sidebarTabWorkspaces.desc", Some("shift+mod+w")),
        "selectPrevSibling" => base(ShortcutScope::Global, "shortcuts.actions.selectPrevSibling.label", "shortcuts.actions.selectPrevSibling.desc", Some("shift+mod+[")),
        "selectNextSibling" => base(ShortcutScope::Global, "shortcuts.actions.selectNextSibling.label", "shortcuts.actions.selectNextSibling.desc", Some("shift+mod+]")),
        "navigateBack" => base(ShortcutScope::Global, "shortcuts.actions.navigateBack.label", "shortcuts.actions.navigateBack.desc", Some(if apple { "mod+[" } else { "alt+arrowleft" })),
        "navigateForward" => base(ShortcutScope::Global, "shortcuts.actions.navigateForward.label", "shortcuts.actions.navigateForward.desc", Some(if apple { "mod+]" } else { "alt+arrowright" })),
        "captureScreenshot" => base(ShortcutScope::Global, "shortcuts.actions.captureScreenshot.label", "shortcuts.actions.captureScreenshot.desc", Some("shift+mod+s")),
        "composer.send" => ShortcutAction { extraBindings: &["mod+enter", "ctrl+enter"], ..base(ShortcutScope::Composer, "shortcuts.actions.send.label", "shortcuts.actions.send.desc", Some("enter")) },
        "composer.newline" => base(ShortcutScope::Composer, "shortcuts.actions.newline.label", "shortcuts.actions.newline.desc", Some("shift+enter")),
        _ => return None,
    };
    Some(action)
}

/// `SHORTCUT_ACTIONS`.
pub fn shortcut_actions(apple: bool) -> Vec<ShortcutAction> {
    SHORTCUT_ACTION_IDS.iter().filter_map(|id| action_definition(*id, apple)).collect()
}

/// `shortcutActionById`.
pub fn shortcut_action_by_id(id: &str, apple: bool) -> Option<ShortcutAction> {
    let id = *SHORTCUT_ACTION_IDS.iter().find(|candidate| **candidate == id)?;
    action_definition(id, apple)
}

/// `MENU_SYNCED_ACTIONS`.
pub const MENU_SYNCED_ACTIONS: &[&str] = &[
    "openSettings",
    "newSession",
    "closeSessionView",
    "openFolder",
    "toggleTerminal",
];

/// `OS_GLOBAL_ACTIONS`.
pub const OS_GLOBAL_ACTIONS: &[&str] = &["summonApp", "captureScreenshot"];

fn is_native_wide_action(id: &str) -> bool {
    MENU_SYNCED_ACTIONS.contains(&id) || OS_GLOBAL_ACTIONS.contains(&id)
}

// ---------------------------------------------------------------------------
// Overrides (`loadOverrides`, `resolvedBinding`, ...)
// ---------------------------------------------------------------------------

/// `loadOverrides`: keeps only known action ids whose stored value is `null`
/// or a binding valid for the action's scope. Hardcoded bindings become
/// `null`, except the enter chords which are dropped entirely.
pub fn load_overrides(raw: Option<&Value>, apple: bool) -> ShortcutOverrides {
    let mut out = ShortcutOverrides::new();
    let Some(Value::Object(raw)) = raw else {
        return out;
    };
    for (id, value) in raw {
        let Some(action) = shortcut_action_by_id(id, apple) else {
            continue;
        };
        match value {
            Value::Null => {
                let _ = out.insert(id.clone(), Value::Null);
            }
            Value::String(binding) if is_valid_binding(binding, action.scope, apple) => {
                if is_hardcoded_binding(binding, apple) || is_hardcoded_find_binding(binding, apple) {
                    if bindings_equivalent(binding, "ctrl+enter", apple) || bindings_equivalent(binding, "mod+enter", apple) {
                        continue;
                    }
                    let _ = out.insert(id.clone(), Value::Null);
                    continue;
                }
                let _ = out.insert(id.clone(), Value::String(binding.clone()));
            }
            _ => {}
        }
    }
    out
}

/// `resolvedBinding`.
pub fn resolved_binding(id: &str, overrides: &ShortcutOverrides, apple: bool) -> Option<String> {
    let action = shortcut_action_by_id(id, apple)?;
    effective_binding(&action, overrides, apple)
}

/// `resolvedBindingKeys`.
pub fn resolved_binding_keys(id: &str, overrides: &ShortcutOverrides, facts: &ShortcutsHostFacts) -> Vec<String> {
    let Some(binding) = resolved_binding(id, overrides, facts.apple) else {
        return Vec::new();
    };
    if !facts.has_desktop_bridge && is_browser_reserved_binding(&binding, facts.apple) {
        return Vec::new();
    }
    bindingKeyNames(&binding)
}

/// `shortcutTooltip`.
pub fn shortcut_tooltip(label: &str, id: &str, overrides: &ShortcutOverrides, facts: &ShortcutsHostFacts) -> ShortcutTooltip {
    ShortcutTooltip { text: label.to_string(), keys: resolved_binding_keys(id, overrides, facts) }
}

// ---------------------------------------------------------------------------
// Bridges (`MenuShortcutBridge`, `GlobalShortcutBridge`)
// ---------------------------------------------------------------------------

/// The `kimiDesktop` menu members.
pub trait MenuShortcutBridge {
    /// `typeof setMenuShortcuts === 'function'`.
    fn has_set_menu_shortcuts(&self) -> bool {
        false
    }
    /// `setMenuShortcuts(bindings)`.
    fn set_menu_shortcuts(&mut self, bindings: &Map<String, Value>) {
        let _ = bindings;
    }
}

/// The `kimiDesktop` OS global shortcut members.
pub trait GlobalShortcutBridge {
    /// `typeof setGlobalShortcut === 'function'`.
    fn has_set_global_shortcut(&self) -> bool {
        false
    }
    /// `setGlobalShortcut(action, binding)`; `Err(())` is a rejected promise.
    fn set_global_shortcut(&mut self, action: &str, binding: Option<String>) -> Result<GlobalShortcutResult, ()> {
        let _ = (action, binding);
        Err(())
    }
    /// `setGlobalShortcutSuspended?`: `None` when the member is absent.
    fn set_global_shortcut_suspended(&mut self, suspended: bool) -> Option<Result<bool, ()>> {
        let _ = suspended;
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopMenuShortcutBridge {
    pub bindings: Map<String, Value>,
}

impl MenuShortcutBridge for DesktopMenuShortcutBridge {
    fn has_set_menu_shortcuts(&self) -> bool { true }
    fn set_menu_shortcuts(&mut self, bindings: &Map<String, Value>) {
        self.bindings = bindings.clone();
    }
}

#[derive(Clone, Debug, Default)]
pub struct DesktopGlobalShortcutBridge {
    pub bindings: std::collections::BTreeMap<String, String>,
    pub suspended: bool,
}

impl GlobalShortcutBridge for DesktopGlobalShortcutBridge {
    fn has_set_global_shortcut(&self) -> bool { true }
    fn set_global_shortcut(&mut self, action: &str, binding: Option<String>) -> Result<GlobalShortcutResult, ()> {
        match binding {
            Some(b) if !b.trim().is_empty() => {
                self.bindings.insert(action.to_string(), b);
            }
            _ => {
                self.bindings.remove(action);
            }
        }
        Ok(GlobalShortcutResult::Ok)
    }
    fn set_global_shortcut_suspended(&mut self, suspended: bool) -> Option<Result<bool, ()>> {
        self.suspended = suspended;
        Some(Ok(suspended))
    }
}

/// `GLOBAL_SHORTCUT_ACTIONS`: OS-wide shortcuts the composable can push.
pub const GLOBAL_SHORTCUT_ACTIONS: &[&str] = &["summonApp", "captureScreenshot"];

/// `GLOBAL_SHORTCUT_ACTIONS` when the screenshot bridge is not supported.
pub const GLOBAL_SHORTCUT_ACTIONS_SUMMON_ONLY: &[&str] = &["summonApp"];

/// The module-level constant: screenshot support requires a window and the
/// bridge member returning `true`.
pub fn global_shortcut_actions_for(window_defined: bool, screenshot_supported: bool) -> &'static [&'static str] {
    if window_defined && screenshot_supported {
        GLOBAL_SHORTCUT_ACTIONS
    } else {
        GLOBAL_SHORTCUT_ACTIONS_SUMMON_ONLY
    }
}

// ---------------------------------------------------------------------------
// Module state (`overrides`, `osGlobalFailures`, `appliedOverrides`, ...)
// ---------------------------------------------------------------------------

/// The module-level singleton state of the composable.
///
/// `globalQueue` and `recordingGlobalShortcut`'s async ordering collapse into
/// plain sequential calls: every queued body runs to completion before the
/// next call starts, which is what the promise chain guarantees in the TS.
pub struct ShortcutsController<'a> {
    pub overrides: ShortcutOverrides,
    /// `osGlobalFailures`: insertion-ordered like the JS object.
    pub os_global_failures: Vec<(String, GlobalShortcutFailureReason)>,
    pub facts: ShortcutsHostFacts,
    global_shortcut_actions: &'static [&'static str],
    recording_global_shortcut: bool,
    main_recording_suspended: bool,
    /// `appliedOverrides: Map<string, string | null | undefined>`.
    applied_overrides: Vec<(String, Option<Option<String>>)>,
    last_focus_retry_at: i64,
    storage: &'a mut dyn StringStorage,
    menu_bridge: Option<&'a mut dyn MenuShortcutBridge>,
    global_bridge: Option<&'a mut dyn GlobalShortcutBridge>,
}

/// `overrides[id]` as `string | null | undefined`.
fn shortcut_override(overrides: &ShortcutOverrides, id: &str) -> Option<Option<String>> {
    match overrides.get(id) {
        Some(Value::String(binding)) => Some(Some(binding.clone())),
        Some(_) => Some(None),
        None => None,
    }
}

impl<'a> ShortcutsController<'a> {
    /// Module init: `reactive(loadOverrides())`. TS then registers the
    /// immediate deep watcher; call [`Self::initialize`] for that run.
    pub fn new(
        facts: ShortcutsHostFacts,
        storage: &'a mut dyn StringStorage,
        menu_bridge: Option<&'a mut dyn MenuShortcutBridge>,
        global_bridge: Option<&'a mut dyn GlobalShortcutBridge>,
    ) -> Self {
        let raw = safe_get_json(&*storage, STORAGE_KEY_SHORTCUT_OVERRIDES);
        Self {
            overrides: load_overrides(raw.as_ref(), facts.apple),
            os_global_failures: Vec::new(),
            global_shortcut_actions: global_shortcut_actions_for(facts.window_defined, facts.screenshot_supported),
            facts,
            recording_global_shortcut: false,
            main_recording_suspended: false,
            applied_overrides: Vec::new(),
            last_focus_retry_at: 0,
            storage,
            menu_bridge,
            global_bridge,
        }
    }

    fn apple(&self) -> bool {
        self.facts.apple
    }

    /// `useShortcutOverrides`.
    pub fn use_shortcut_overrides(&self) -> &ShortcutOverrides {
        &self.overrides
    }

    /// `resolvedBinding` against this controller's overrides.
    pub fn resolved_binding(&self, id: &str) -> Option<String> {
        resolved_binding(id, &self.overrides, self.apple())
    }

    /// `resolvedBindingKeys` against this controller's overrides.
    pub fn resolved_binding_keys(&self, id: &str) -> Vec<String> {
        resolved_binding_keys(id, &self.overrides, &self.facts)
    }

    /// `shortcutTooltip` against this controller's overrides.
    pub fn shortcut_tooltip(&self, label: &str, id: &str) -> ShortcutTooltip {
        shortcut_tooltip(label, id, &self.overrides, &self.facts)
    }

    /// `setShortcutBinding`.
    pub fn set_shortcut_binding(&mut self, id: &str, binding: Option<&str>) -> bool {
        let Some(action) = shortcut_action_by_id(id, self.apple()) else {
            return false;
        };
        if let Some(binding) = binding {
            if !is_valid_binding(binding, action.scope, self.apple()) {
                return false;
            }
        }
        let next = binding.map(|binding| Value::String(binding.to_string())).unwrap_or(Value::Null);
        let changed = self.overrides.get(id) != Some(&next);
        let _ = self.overrides.insert(id.to_string(), next);
        if changed {
            self.flush_overrides();
        }
        true
    }

    /// `resetShortcutBinding`.
    pub fn reset_shortcut_binding(&mut self, id: &str) {
        if self.overrides.shift_remove(id).is_some() {
            self.flush_overrides();
        }
    }

    /// `resetAllShortcutBindings`.
    pub fn reset_all_shortcut_bindings(&mut self) {
        let ids: Vec<String> = self.overrides.keys().cloned().collect();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            let _ = self.overrides.shift_remove(&id);
        }
        self.flush_overrides();
    }

    /// `isShortcutCustomized`: `id in overrides`.
    pub fn is_shortcut_customized(&self, id: &str) -> bool {
        self.overrides.contains_key(id)
    }

    /// `osGlobalFailures[id]`.
    pub fn os_global_failure(&self, id: &str) -> Option<GlobalShortcutFailureReason> {
        self.os_global_failures.iter().find(|(key, _)| key == id).map(|(_, reason)| reason.clone())
    }

    /// The immediate run of the `overrides` watcher at module load.
    pub fn initialize(&mut self) {
        self.flush_overrides();
    }

    /// The `watch(overrides, ..., { deep: true })` callback: persist, push the
    /// menu accelerators, then push the OS global shortcuts.
    fn flush_overrides(&mut self) {
        let snapshot = Value::Object(self.overrides.clone());
        safe_set_json(&mut *self.storage, STORAGE_KEY_SHORTCUT_OVERRIDES, &snapshot);
        self.push_menu_shortcuts();
        self.push_global_shortcuts(false);
    }

    /// `pushMenuShortcuts`.
    fn push_menu_shortcuts(&mut self) {
        if !self.facts.window_defined {
            return;
        }
        let has_setter = self.menu_bridge.as_ref().map(|bridge| bridge.has_set_menu_shortcuts()).unwrap_or(false);
        if !has_setter {
            return;
        }
        let mut bindings = Map::new();
        for id in MENU_SYNCED_ACTIONS {
            let resolved = resolved_binding(id, &self.overrides, self.apple());
            let _ = bindings.insert((*id).to_string(), resolved.map(Value::String).unwrap_or(Value::Null));
        }
        if let Some(bridge) = self.menu_bridge.as_deref_mut() {
            bridge.set_menu_shortcuts(&bindings);
        }
    }

    /// `ensureResumed`: clears a recording suspension before any push.
    fn ensure_resumed(&mut self) -> bool {
        if !self.main_recording_suspended {
            return true;
        }
        let resumed = self.global_bridge.as_deref_mut().and_then(|bridge| bridge.set_global_shortcut_suspended(false));
        if matches!(resumed, Some(Err(()))) {
            let actions = self.global_shortcut_actions;
            for id in actions {
                self.set_os_global_failure(id, Some(GlobalShortcutFailureReason::Conflicted));
            }
            return false;
        }
        self.main_recording_suspended = false;
        true
    }

    /// `pushGlobalShortcuts`: pushes every action whose requested override
    /// changed (or all of them when `force`), tracking the applied values.
    fn push_global_shortcuts(&mut self, force: bool) {
        if self.recording_global_shortcut {
            return;
        }
        if !self.facts.window_defined {
            return;
        }
        let has_setter = self.global_bridge.as_ref().map(|bridge| bridge.has_set_global_shortcut()).unwrap_or(false);
        if !has_setter {
            return;
        }
        if !self.ensure_resumed() {
            return;
        }
        let actions = self.global_shortcut_actions;
        for id in actions {
            let id = *id;
            let requested = shortcut_override(&self.overrides, id);
            let unchanged = !force
                && self
                    .applied_overrides
                    .iter()
                    .any(|(key, applied)| key == id && *applied == requested);
            if unchanged {
                self.set_os_global_failure(id, None);
                continue;
            }
            let binding = resolved_binding(id, &self.overrides, self.apple());
            let reply = self.global_bridge.as_deref_mut().map(|bridge| bridge.set_global_shortcut(id, binding));
            let result = reply
                .unwrap_or(Err(()))
                .unwrap_or(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted));
            match result {
                GlobalShortcutResult::Ok => {
                    self.set_applied_override(id, requested);
                    self.set_os_global_failure(id, None);
                }
                GlobalShortcutResult::Failed(reason) => {
                    self.applied_overrides.retain(|(key, _)| key.as_str() != id);
                    self.set_os_global_failure(id, Some(reason));
                }
            }
        }
    }

    /// `setGlobalShortcutRecording`. `nextTick()` and the promise queue only
    /// order work, which a synchronous call already guarantees.
    pub fn set_global_shortcut_recording(&mut self, suspended: bool) {
        if suspended {
            self.recording_global_shortcut = true;
        }
        let result = self.global_bridge.as_deref_mut().and_then(|bridge| bridge.set_global_shortcut_suspended(suspended));
        match result {
            Some(Err(())) => {
                let actions = self.global_shortcut_actions;
                for id in actions {
                    self.set_os_global_failure(id, Some(GlobalShortcutFailureReason::Conflicted));
                }
            }
            _ => self.main_recording_suspended = suspended,
        }
        if !suspended {
            self.recording_global_shortcut = false;
            self.push_global_shortcuts(true);
        }
    }

    /// The `window` `focus` listener body, with the retry throttle.
    pub fn on_window_focus(&mut self, now_ms: i64) {
        if !self.facts.window_defined {
            return;
        }
        if now_ms - self.last_focus_retry_at < FOCUS_RETRY_THROTTLE_MS {
            return;
        }
        self.last_focus_retry_at = now_ms;
        self.push_global_shortcuts(true);
    }

    fn set_os_global_failure(&mut self, id: &str, reason: Option<GlobalShortcutFailureReason>) {
        match reason {
            Some(reason) => match self.os_global_failures.iter_mut().find(|(key, _)| key.as_str() == id) {
                Some((_, slot)) => *slot = reason,
                None => self.os_global_failures.push((id.to_string(), reason)),
            },
            None => self.os_global_failures.retain(|(key, _)| key.as_str() != id),
        }
    }

    fn set_applied_override(&mut self, id: &str, value: Option<Option<String>>) {
        match self.applied_overrides.iter_mut().find(|(key, _)| key.as_str() == id) {
            Some((_, slot)) => *slot = value,
            None => self.applied_overrides.push((id.to_string(), value)),
        }
    }
}

/// `matchShortcutAction`: the first action of `scope` whose effective binding
/// matches, skipping browser-reserved bindings when there is no desktop bridge.
pub fn match_shortcut_action(
    event: &ShortcutKeyEvent,
    scope: ShortcutScope,
    overrides: &ShortcutOverrides,
    facts: &ShortcutsHostFacts,
) -> Option<ShortcutActionId> {
    for action in shortcut_actions(facts.apple) {
        if action.scope != scope {
            continue;
        }
        let Some(binding) = resolved_binding(action.id, overrides, facts.apple) else {
            continue;
        };
        if !match_binding(event, &binding, facts.apple) {
            continue;
        }
        if !facts.has_desktop_bridge && is_browser_reserved_binding(&binding, facts.apple) {
            continue;
        }
        return Some(action.id);
    }
    None
}

/// `terminalPassesChordToPty`.
pub fn terminal_passes_chord_to_pty(event: &ShortcutKeyEvent, action_id: &str, is_macos_desktop: bool) -> bool {
    if matches!(action_id, "toggleTerminal" | "toggleRightPanel" | "nextPanelTab" | "previousPanelTab") {
        return false;
    }
    if is_macos_desktop {
        return event.ctrlKey && !event.metaKey && !event.altKey;
    }
    true
}

/// `isTerminalCopyChord`.
pub fn is_terminal_copy_chord(event: &ShortcutKeyEvent, is_macos_desktop: bool, apple: bool) -> bool {
    !is_macos_desktop && match_binding(event, "ctrl+c", apple)
}

/// `isTerminalClearChord`.
pub fn is_terminal_clear_chord(event: &ShortcutKeyEvent, is_macos_desktop: bool, apple: bool) -> bool {
    is_macos_desktop && match_binding(event, "mod+k", apple)
}

// ---------------------------------------------------------------------------
// keymap.ts helpers the composable imports (not yet ported by keymap.rs)
// ---------------------------------------------------------------------------

/// `ShortcutKeyEvent`: the keyboard event facts `matchBinding` reads.
#[derive(Default)]
pub struct ShortcutKeyEvent {
    pub key: String,
    pub code: Option<String>,
    pub metaKey: bool,
    pub ctrlKey: bool,
    pub altKey: bool,
    pub shiftKey: bool,
    /// `getModifierState?`.
    pub getModifierState: Option<Box<dyn Fn(&str) -> bool>>,
}

impl ShortcutKeyEvent {
    pub fn new(key: &str) -> Self {
        Self { key: key.to_string(), ..Default::default() }
    }

    pub fn with_code(mut self, code: &str) -> Self {
        self.code = Some(code.to_string());
        self
    }

    fn modifier_state(&self, modifier: &str) -> bool {
        self.getModifierState.as_ref().map(|query| query(modifier)).unwrap_or(false)
    }
}

/// `BARE_ALLOWED_KEYS`.
pub const BARE_ALLOWED_KEYS: &[&str] = &[
    "enter", "escape", "tab", "space", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "arrowup",
    "arrowdown", "arrowleft", "arrowright", "f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12",
];

/// `F_KEYS`.
pub const F_KEYS: &[&str] = &["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f8", "f9", "f10", "f11", "f12"];

/// `isValidBinding`.
pub fn is_valid_binding(binding: &str, scope: ShortcutScope, apple: bool) -> bool {
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    if parsed.r#mod || parsed.ctrl {
        return true;
    }
    if parsed.alt {
        if apple && !BARE_ALLOWED_KEYS.contains(&parsed.key.as_str()) {
            return false;
        }
        return true;
    }
    match scope {
        ShortcutScope::Global => F_KEYS.contains(&parsed.key.as_str()),
        ShortcutScope::Composer => parsed.key == "enter",
        ShortcutScope::Conversation => BARE_ALLOWED_KEYS.contains(&parsed.key.as_str()),
    }
}

/// `matchBinding`.
pub fn match_binding(event: &ShortcutKeyEvent, binding: &str, apple: bool) -> bool {
    if event.getModifierState.is_some() && event.modifier_state("AltGraph") {
        return false;
    }
    let Some(parsed) = parse_binding(binding) else {
        return false;
    };
    let code_key = event.code.as_deref().filter(|code| !code.is_empty()).and_then(key_name_from_code);
    let key = match &code_key {
        Some(code) => Some(code.clone()),
        None => normalize_event_key(&event.key),
    };
    let Some(key) = key else {
        return false;
    };
    if key != parsed.key {
        return false;
    }

    if apple
        && parsed.alt
        && !parsed.r#mod
        && !parsed.ctrl
        && event.altKey
        && !event.metaKey
        && !event.ctrlKey
        && code_key.is_some()
        && normalize_event_key(&event.key).as_deref() != code_key.as_deref()
    {
        return false;
    }

    let need_meta = apple && parsed.r#mod;
    let need_ctrl = if apple { parsed.ctrl } else { parsed.r#mod || parsed.ctrl };
    event.metaKey == need_meta
        && event.ctrlKey == need_ctrl
        && event.altKey == parsed.alt
        && event.shiftKey == parsed.shift
}

/// `bindingsEquivalent`.
pub fn bindings_equivalent(a: &str, b: &str, apple: bool) -> bool {
    let (Some(pa), Some(pb)) = (parse_binding(a), parse_binding(b)) else {
        return a == b;
    };
    if pa.key != pb.key || pa.alt != pb.alt || pa.shift != pb.shift {
        return false;
    }
    if apple {
        return pa.r#mod == pb.r#mod && pa.ctrl == pb.ctrl;
    }
    (pa.r#mod || pa.ctrl) == (pb.r#mod || pb.ctrl)
}

/// `effectiveBinding`: an override wins (including `null`); otherwise the
/// default is suppressed when a competing action overrides it.
pub fn effective_binding(action: &ShortcutAction, overrides: &ShortcutOverrides, apple: bool) -> Option<String> {
    if let Some(requested) = shortcut_override(overrides, action.id) {
        return requested;
    }
    let default_binding = action.defaultBinding?;
    for other in shortcut_actions(apple) {
        if other.id == action.id {
            continue;
        }
        let Some(Value::String(other_binding)) = overrides.get(other.id) else {
            continue;
        };
        let competes = other.scope == action.scope || is_native_wide_action(other.id) || is_native_wide_action(action.id);
        if competes && bindings_equivalent(other_binding, default_binding, apple) {
            return None;
        }
    }
    Some(default_binding.to_string())
}

/// `RESERVED_BROWSER_COMMON` (the shared prefix of both per-platform lists).
pub const RESERVED_BROWSER_COMMON: &[&str] = &[
    "mod+n",
    "mod+w",
    "shift+mod+w",
    "mod+o",
    "shift+mod+d",
    "shift+mod+[",
    "shift+mod+]",
    "ctrl+tab",
    "ctrl+shift+tab",
];

/// `RESERVED_BROWSER_BINDINGS.apple`.
pub const RESERVED_BROWSER_BINDINGS_APPLE: &[&str] = &[
    "mod+n",
    "mod+w",
    "shift+mod+w",
    "mod+o",
    "shift+mod+d",
    "shift+mod+[",
    "shift+mod+]",
    "ctrl+tab",
    "ctrl+shift+tab",
    "alt+mod+b",
    "mod+,",
];

/// `RESERVED_BROWSER_BINDINGS.other`.
pub const RESERVED_BROWSER_BINDINGS_OTHER: &[&str] = &[
    "mod+n",
    "mod+w",
    "shift+mod+w",
    "mod+o",
    "shift+mod+d",
    "shift+mod+[",
    "shift+mod+]",
    "ctrl+tab",
    "ctrl+shift+tab",
    "mod+k",
    "shift+mod+o",
    "shift+mod+b",
];

/// `isBrowserReservedBinding`.
pub fn is_browser_reserved_binding(binding: &str, apple: bool) -> bool {
    let list = if apple { RESERVED_BROWSER_BINDINGS_APPLE } else { RESERVED_BROWSER_BINDINGS_OTHER };
    list.iter().any(|entry| bindings_equivalent(entry, binding, apple))
}

/// `HARDCODED_BINDINGS`.
pub const HARDCODED_BINDINGS: &[&str] = &["ctrl+s", "mod+s", "ctrl+enter", "mod+enter"];

/// `isHardcodedBinding`.
pub fn is_hardcoded_binding(binding: &str, apple: bool) -> bool {
    HARDCODED_BINDINGS.iter().any(|hardcoded| bindings_equivalent(hardcoded, binding, apple))
}

/// `HARDCODED_FIND_BINDINGS`.
pub const HARDCODED_FIND_BINDINGS: &[&str] = &["mod+f"];

/// `isHardcodedFindBinding`.
pub fn is_hardcoded_find_binding(binding: &str, apple: bool) -> bool {
    HARDCODED_FIND_BINDINGS.iter().any(|hardcoded| bindings_equivalent(hardcoded, binding, apple))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::{json, Value};
    use serde_json::Map;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    #[derive(Default)]
    struct MemoryStorage {
        data: Rc<RefCell<HashMap<String, String>>>,
    }

    impl StringStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.data.borrow().get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.data.borrow_mut().insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.data.borrow_mut().remove(key);
            Ok(())
        }
    }

    #[derive(Clone)]
    struct BridgeLog {
        menu: Rc<RefCell<Vec<Map<String, Value>>>>,
        global: Rc<RefCell<Vec<(String, Option<String>)>>>,
        suspended: Rc<RefCell<Vec<bool>>>,
        global_reply: Rc<RefCell<Result<GlobalShortcutResult, ()>>>,
        suspended_reply: Rc<RefCell<Option<Result<bool, ()>>>>,
        menu_present: bool,
        global_present: bool,
    }

    impl Default for BridgeLog {
        fn default() -> Self {
            Self {
                menu: Rc::default(),
                global: Rc::default(),
                suspended: Rc::default(),
                global_reply: Rc::new(RefCell::new(Ok(GlobalShortcutResult::Ok))),
                suspended_reply: Rc::default(),
                menu_present: true,
                global_present: true,
            }
        }
    }

    struct MenuBridge {
        log: BridgeLog,
    }

    impl MenuShortcutBridge for MenuBridge {
        fn has_set_menu_shortcuts(&self) -> bool {
            self.log.menu_present
        }
        fn set_menu_shortcuts(&mut self, bindings: &Map<String, Value>) {
            self.log.menu.borrow_mut().push(bindings.clone());
        }
    }

    struct GlobalBridge {
        log: BridgeLog,
    }

    impl GlobalShortcutBridge for GlobalBridge {
        fn has_set_global_shortcut(&self) -> bool {
            self.log.global_present
        }
        fn set_global_shortcut(&mut self, action: &str, binding: Option<String>) -> Result<GlobalShortcutResult, ()> {
            self.log.global.borrow_mut().push((action.to_string(), binding));
            self.log.global_reply.borrow().clone()
        }
        fn set_global_shortcut_suspended(&mut self, suspended: bool) -> Option<Result<bool, ()>> {
            self.log.suspended.borrow_mut().push(suspended);
            self.log.suspended_reply.borrow().clone()
        }
    }

    fn facts() -> ShortcutsHostFacts {
        ShortcutsHostFacts {
            apple: false,
            has_desktop_bridge: true,
            is_macos_desktop: false,
            window_defined: true,
            screenshot_supported: true,
        }
    }

    #[core::prelude::v1::test]
    fn loads_only_known_valid_overrides() {
        let raw = json!({
            "newSession": "mod+shift+n",
            "unknownAction": "mod+x",
            "toggleSidebar": null,
            "composer.send": "mod+enter",
            "searchSessions": "mod+s",
            "openFolder": "not a binding",
            "toggleTerminal": 42,
        });
        let loaded = load_overrides(Some(&raw), false);
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded.get("newSession"), Some(&json!("mod+shift+n")));
        assert_eq!(loaded.get("toggleSidebar"), Some(&json!(null)));
        assert_eq!(loaded.get("searchSessions"), Some(&json!(null)));

        // Non-object payloads are discarded.
        assert!(load_overrides(None, false).is_empty());
        assert!(load_overrides(Some(&json!([1, 2])), false).is_empty());
        assert!(load_overrides(Some(&json!("x")), false).is_empty());

        // Bare alt is only a valid binding off Apple.
        let alt = json!({ "toggleSidebar": "alt+k" });
        assert_eq!(load_overrides(Some(&alt), false).len(), 1);
        assert!(load_overrides(Some(&alt), true).is_empty());
    }

    #[core::prelude::v1::test]
    fn resolves_bindings_and_hides_browser_reserved_keys_without_bridge() {
        let mut overrides = ShortcutOverrides::new();
        assert_eq!(resolved_binding("newSession", &overrides, false), Some("mod+n".to_string()));
        assert_eq!(resolved_binding("nope", &overrides, false), None);
        let no_bridge = ShortcutsHostFacts { has_desktop_bridge: false, ..facts() };
        assert!(resolved_binding_keys("newSession", &overrides, &no_bridge).is_empty());
        assert_eq!(resolved_binding_keys("newSession", &overrides, &facts()), vec!["mod", "n"]);
        assert_eq!(
            shortcut_tooltip("New session", "newSession", &overrides, &facts()),
            ShortcutTooltip { text: "New session".to_string(), keys: vec!["mod".to_string(), "n".to_string()] }
        );

        overrides.insert("newSession".to_string(), Value::Null);
        assert_eq!(resolved_binding("newSession", &overrides, false), None);
        assert!(resolved_binding_keys("newSession", &overrides, &facts()).is_empty());

        overrides.insert("newSession".to_string(), json!("shift+mod+x"));
        assert_eq!(resolved_binding_keys("newSession", &overrides, &facts()), vec!["shift", "mod", "x"]);
    }

    #[core::prelude::v1::test]
    fn effective_binding_prefers_overrides_and_drops_competing_defaults() {
        let new_session = shortcut_action_by_id("newSession", false).unwrap();
        let toggle_sidebar = shortcut_action_by_id("toggleSidebar", false).unwrap();
        let mut overrides = ShortcutOverrides::new();
        assert_eq!(effective_binding(&new_session, &overrides, false), Some("mod+n".to_string()));

        overrides.insert("newSession".to_string(), json!("mod+shift+n"));
        assert_eq!(effective_binding(&new_session, &overrides, false), Some("mod+shift+n".to_string()));
        overrides.insert("newSession".to_string(), Value::Null);
        assert_eq!(effective_binding(&new_session, &overrides, false), None);

        // A same-scope override that shadows the default suppresses it.
        let mut overrides = ShortcutOverrides::new();
        overrides.insert("toggleSidebar".to_string(), json!("ctrl+n"));
        assert_eq!(effective_binding(&new_session, &overrides, false), None);

        // Different scopes only compete for native-wide actions.
        let mut overrides = ShortcutOverrides::new();
        overrides.insert("composer.send".to_string(), json!("ctrl+b"));
        assert_eq!(effective_binding(&toggle_sidebar, &overrides, false), Some("mod+b".to_string()));
        // Native-wide actions compete across scopes; mod+n and ctrl+n collide off Apple.
        overrides.insert("composer.send".to_string(), json!("ctrl+n"));
        assert_eq!(effective_binding(&new_session, &overrides, false), None);

        // A null override never competes.
        let mut overrides = ShortcutOverrides::new();
        overrides.insert("toggleSidebar".to_string(), Value::Null);
        assert_eq!(effective_binding(&new_session, &overrides, false), Some("mod+n".to_string()));

        // The navigate defaults follow the platform.
        let navigate_back = shortcut_action_by_id("navigateBack", true).unwrap();
        assert_eq!(effective_binding(&navigate_back, &ShortcutOverrides::new(), true), Some("mod+[".to_string()));
    }

    #[core::prelude::v1::test]
    fn set_reset_and_clear_overrides() {
        let mut storage = MemoryStorage::default();
        let stored = storage.data.clone();
        let log = BridgeLog::default();
        let mut menu = MenuBridge { log: log.clone() };
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, Some(&mut menu), Some(&mut global));

        assert!(controller.set_shortcut_binding("newSession", Some("mod+shift+n")));
        assert!(controller.is_shortcut_customized("newSession"));
        assert_eq!(controller.overrides.get("newSession"), Some(&json!("mod+shift+n")));
        assert_eq!(
            stored.borrow().get(STORAGE_KEY_SHORTCUT_OVERRIDES).map(String::as_str),
            Some("{\"newSession\":\"mod+shift+n\"}")
        );

        // Invalid and unknown bindings are rejected without touching overrides.
        assert!(!controller.set_shortcut_binding("newSession", Some("a")));
        assert!(!controller.set_shortcut_binding("nope", Some("mod+a")));
        assert_eq!(controller.overrides.get("newSession"), Some(&json!("mod+shift+n")));

        // Re-setting the same value does not re-run the watcher.
        let menu_pushes = log.menu.borrow().len();
        assert!(controller.set_shortcut_binding("newSession", Some("mod+shift+n")));
        assert_eq!(log.menu.borrow().len(), menu_pushes);

        // A `null` override stays an own key until reset.
        assert!(controller.set_shortcut_binding("newSession", None));
        assert!(controller.is_shortcut_customized("newSession"));
        assert_eq!(controller.overrides.get("newSession"), Some(&json!(null)));
        controller.reset_shortcut_binding("newSession");
        assert!(!controller.is_shortcut_customized("newSession"));

        controller.set_shortcut_binding("newSession", Some("mod+shift+n"));
        controller.set_shortcut_binding("toggleSidebar", Some("mod+shift+b"));
        controller.reset_all_shortcut_bindings();
        assert!(controller.overrides.is_empty());
        assert_eq!(stored.borrow().get(STORAGE_KEY_SHORTCUT_OVERRIDES).map(String::as_str), Some("{}"));
    }

    #[core::prelude::v1::test]
    fn menu_bindings_are_pushed_for_synced_actions() {
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut menu = MenuBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, Some(&mut menu), None);
        controller.initialize();
        let bindings = log.menu.borrow()[0].clone();
        assert_eq!(bindings.len(), MENU_SYNCED_ACTIONS.len());
        let keys: Vec<&str> = bindings.keys().map(String::as_str).collect();
        assert_eq!(keys, MENU_SYNCED_ACTIONS.to_vec());
        assert_eq!(bindings.get("openSettings"), Some(&json!("mod+,")));
        assert_eq!(bindings.get("newSession"), Some(&json!("mod+n")));
        assert_eq!(bindings.get("closeSessionView"), Some(&json!("mod+w")));
        assert_eq!(bindings.get("openFolder"), Some(&json!("mod+o")));
        assert_eq!(bindings.get("toggleTerminal"), Some(&json!("ctrl+`")));

        // No window: nothing is pushed.
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut menu = MenuBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(
            ShortcutsHostFacts { window_defined: false, ..facts() },
            &mut storage,
            Some(&mut menu),
            None,
        );
        controller.initialize();
        assert!(log.menu.borrow().is_empty());

        // No menu member: nothing is pushed.
        let mut storage = MemoryStorage::default();
        let log = BridgeLog { menu_present: false, ..BridgeLog::default() };
        let mut menu = MenuBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, Some(&mut menu), None);
        controller.initialize();
        assert!(log.menu.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn global_push_tracks_applied_state_and_failures() {
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, None, Some(&mut global));
        controller.initialize();
        assert_eq!(
            *log.global.borrow(),
            vec![
                ("summonApp".to_string(), Some("shift+mod+space".to_string())),
                ("captureScreenshot".to_string(), Some("shift+mod+s".to_string())),
            ]
        );

        // Only the action whose requested override changed is re-sent.
        assert!(controller.set_shortcut_binding("summonApp", Some("shift+mod+z")));
        assert_eq!(log.global.borrow().len(), 3);
        assert_eq!(log.global.borrow()[2], ("summonApp".to_string(), Some("shift+mod+z".to_string())));

        // A failed set records the reason and forgets the applied value.
        *log.global_reply.borrow_mut() = Ok(GlobalShortcutResult::Failed(GlobalShortcutFailureReason::Conflicted));
        assert!(controller.set_shortcut_binding("summonApp", Some("shift+mod+y")));
        assert_eq!(controller.os_global_failure("summonApp"), Some(GlobalShortcutFailureReason::Conflicted));
        assert_eq!(log.global.borrow().len(), 4);

        // A rejected promise is treated as `conflicted` too.
        *log.global_reply.borrow_mut() = Err(());
        assert!(controller.set_shortcut_binding("summonApp", Some("shift+mod+x")));
        assert_eq!(controller.os_global_failure("summonApp"), Some(GlobalShortcutFailureReason::Conflicted));

        // The next push retries the failed action and clears the failure.
        *log.global_reply.borrow_mut() = Ok(GlobalShortcutResult::Ok);
        let before = log.global.borrow().len();
        assert!(controller.set_shortcut_binding("toggleSidebar", Some("mod+shift+b")));
        assert_eq!(log.global.borrow().len(), before + 1);
        assert_eq!(log.global.borrow().last().unwrap().0, "summonApp");
        assert_eq!(controller.os_global_failure("summonApp"), None);

        // Forced pushes re-send everything.
        let before = log.global.borrow().len();
        controller.on_window_focus(1_000_000);
        assert_eq!(log.global.borrow().len(), before + 2);
    }

    #[core::prelude::v1::test]
    fn ensure_resumed_reports_conflicts() {
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, None, Some(&mut global));
        controller.initialize();
        assert_eq!(log.global.borrow().len(), 2);

        // A recording session left the OS shortcuts suspended and resuming fails.
        controller.main_recording_suspended = true;
        *log.suspended_reply.borrow_mut() = Some(Err(()));
        controller.on_window_focus(1_000_000);
        assert_eq!(*log.suspended.borrow(), vec![false]);
        assert_eq!(controller.os_global_failure("summonApp"), Some(GlobalShortcutFailureReason::Conflicted));
        assert_eq!(controller.os_global_failure("captureScreenshot"), Some(GlobalShortcutFailureReason::Conflicted));
        assert_eq!(log.global.borrow().len(), 2);
        assert!(controller.main_recording_suspended);

        // Once resuming succeeds, unchanged actions are skipped and the stale
        // failures are cleared.
        *log.suspended_reply.borrow_mut() = Some(Ok(true));
        controller.on_window_focus(2_000_000);
        assert!(!controller.main_recording_suspended);
        assert_eq!(controller.os_global_failure("summonApp"), None);
        assert_eq!(controller.os_global_failure("captureScreenshot"), None);
        assert_eq!(log.global.borrow().len(), 4);
    }

    #[core::prelude::v1::test]
    fn recording_suspends_then_forces_push() {
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        *log.suspended_reply.borrow_mut() = Some(Ok(true));
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, None, Some(&mut global));

        controller.set_global_shortcut_recording(true);
        assert_eq!(*log.suspended.borrow(), vec![true]);
        assert!(controller.recording_global_shortcut);
        assert!(controller.main_recording_suspended);
        assert!(log.global.borrow().is_empty());

        // While recording, pushes are dropped.
        controller.on_window_focus(1_000_000);
        assert!(log.global.borrow().is_empty());

        controller.set_global_shortcut_recording(false);
        assert_eq!(*log.suspended.borrow(), vec![true, false]);
        assert!(!controller.recording_global_shortcut);
        assert!(!controller.main_recording_suspended);
        // Recording end forces a push of every action.
        assert_eq!(log.global.borrow().len(), 2);
    }

    #[core::prelude::v1::test]
    fn focus_retries_are_throttled() {
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(facts(), &mut storage, None, Some(&mut global));
        controller.on_window_focus(1_000);
        assert!(log.global.borrow().is_empty());
        controller.on_window_focus(15_000);
        assert_eq!(log.global.borrow().len(), 2);
        controller.on_window_focus(29_999);
        assert_eq!(log.global.borrow().len(), 2);
        controller.on_window_focus(30_000);
        assert_eq!(log.global.borrow().len(), 4);

        // No window, no listener.
        let mut storage = MemoryStorage::default();
        let log = BridgeLog::default();
        let mut global = GlobalBridge { log: log.clone() };
        let mut controller = ShortcutsController::new(
            ShortcutsHostFacts { window_defined: false, ..facts() },
            &mut storage,
            None,
            Some(&mut global),
        );
        controller.on_window_focus(1_000_000);
        assert!(log.global.borrow().is_empty());
    }

    #[core::prelude::v1::test]
    fn match_shortcut_action_skips_browser_reserved_bindings_without_bridge() {
        let mut ctrl_n = ShortcutKeyEvent::new("n");
        ctrl_n.ctrlKey = true;
        let overrides = ShortcutOverrides::new();
        let no_bridge = ShortcutsHostFacts { has_desktop_bridge: false, ..facts() };
        // `mod+n` is browser-reserved, so it is skipped without a bridge.
        assert_eq!(match_shortcut_action(&ctrl_n, ShortcutScope::Global, &overrides, &no_bridge), None);
        assert_eq!(match_shortcut_action(&ctrl_n, ShortcutScope::Global, &overrides, &facts()), Some("newSession"));

        // Bare enter is the composer send binding in the composer scope only.
        let enter = ShortcutKeyEvent::new("enter");
        assert_eq!(match_shortcut_action(&enter, ShortcutScope::Composer, &overrides, &no_bridge), Some("composer.send"));
        assert_eq!(match_shortcut_action(&enter, ShortcutScope::Global, &overrides, &no_bridge), None);

        // An override wins for the action it belongs to.
        let mut custom = ShortcutOverrides::new();
        let _ = custom.insert("searchSessions".to_string(), json!("ctrl+shift+j"));
        let mut event = ShortcutKeyEvent::new("j");
        event.ctrlKey = true;
        event.shiftKey = true;
        assert_eq!(match_shortcut_action(&event, ShortcutScope::Global, &custom, &no_bridge), Some("searchSessions"));
    }

    #[core::prelude::v1::test]
    fn match_binding_honors_modifiers_codes_and_altgraph() {
        let mut ctrl_k = ShortcutKeyEvent::new("k");
        ctrl_k.ctrlKey = true;
        assert!(match_binding(&ctrl_k, "ctrl+k", false));
        assert!(match_binding(&ctrl_k, "mod+k", false));
        assert!(!match_binding(&ctrl_k, "mod+k", true));

        let mut meta_k = ShortcutKeyEvent::new("k");
        meta_k.metaKey = true;
        assert!(match_binding(&meta_k, "mod+k", true));
        assert!(!match_binding(&meta_k, "mod+k", false));

        let mut ctrl_shift_k = ShortcutKeyEvent::new("k");
        ctrl_shift_k.ctrlKey = true;
        ctrl_shift_k.shiftKey = true;
        assert!(!match_binding(&ctrl_shift_k, "ctrl+k", false));

        // `code` names the key whenever it is present.
        let mut code_event = ShortcutKeyEvent::new("Dead").with_code("KeyK");
        code_event.ctrlKey = true;
        assert!(match_binding(&code_event, "mod+k", false));

        // AltGraph never matches.
        let mut altgraph = ShortcutKeyEvent::new("k");
        altgraph.ctrlKey = true;
        altgraph.altKey = true;
        altgraph.getModifierState = Some(Box::new(|modifier: &str| modifier == "AltGraph"));
        assert!(!match_binding(&altgraph, "ctrl+alt+k", false));

        // Apple alt-only bindings reject a different key for the same code.
        let mut apple_alt = ShortcutKeyEvent::new("µ").with_code("KeyM");
        apple_alt.altKey = true;
        assert!(!match_binding(&apple_alt, "alt+m", true));
        let mut apple_alt_ok = ShortcutKeyEvent::new("m").with_code("KeyM");
        apple_alt_ok.altKey = true;
        assert!(match_binding(&apple_alt_ok, "alt+m", true));

        // Unparseable bindings and bare modifier keys never match.
        assert!(!match_binding(&ctrl_k, "a+b", false));
        let control = ShortcutKeyEvent::new("Control");
        assert!(!match_binding(&control, "ctrl+enter", false));
    }

    #[core::prelude::v1::test]
    fn binding_validity_follows_scope_and_platform() {
        assert!(is_valid_binding("f5", ShortcutScope::Global, false));
        assert!(!is_valid_binding("a", ShortcutScope::Global, false));
        assert!(is_valid_binding("enter", ShortcutScope::Composer, false));
        assert!(!is_valid_binding("a", ShortcutScope::Composer, false));
        assert!(is_valid_binding("escape", ShortcutScope::Conversation, false));
        assert!(!is_valid_binding("a", ShortcutScope::Conversation, false));
        assert!(is_valid_binding("mod+a", ShortcutScope::Global, false));
        // Apple rejects bare alt combinations outside the allowed keys.
        assert!(is_valid_binding("alt+a", ShortcutScope::Global, false));
        assert!(!is_valid_binding("alt+a", ShortcutScope::Global, true));
        assert!(is_valid_binding("alt+enter", ShortcutScope::Global, true));
        assert!(!is_valid_binding("mod+mod+a", ShortcutScope::Global, false));
        assert!(!is_valid_binding("", ShortcutScope::Global, false));
    }

    #[core::prelude::v1::test]
    fn bindings_equivalent_compares_modifiers_by_platform() {
        assert!(bindings_equivalent("ctrl+k", "mod+k", false));
        assert!(!bindings_equivalent("ctrl+k", "mod+k", true));
        assert!(bindings_equivalent("mod+k", "mod+k", true));
        assert!(!bindings_equivalent("alt+k", "k", false));
        assert!(!bindings_equivalent("shift+k", "k", false));
        assert!(bindings_equivalent("ctrl+enter", "mod+enter", false));
        // Unparseable bindings fall back to string equality.
        assert!(bindings_equivalent("not+binding", "not+binding", false));
        assert!(!bindings_equivalent("not+binding", "other", false));
    }

    #[core::prelude::v1::test]
    fn browser_reserved_lists_follow_platform() {
        assert!(is_browser_reserved_binding("mod+n", true));
        assert!(is_browser_reserved_binding("mod+n", false));
        assert!(!is_browser_reserved_binding("mod+k", true));
        assert!(is_browser_reserved_binding("mod+k", false));
        assert!(is_browser_reserved_binding("mod+,", true));
        assert!(!is_browser_reserved_binding("mod+,", false));
        assert!(is_browser_reserved_binding("alt+mod+b", true));
        assert!(is_browser_reserved_binding("shift+mod+b", false));
        assert!(!is_browser_reserved_binding("shift+mod+b", true));
        // Equivalence folds ctrl into mod off Apple.
        assert!(is_browser_reserved_binding("ctrl+n", false));
        assert!(!is_browser_reserved_binding("ctrl+n", true));
    }

    #[core::prelude::v1::test]
    fn terminal_chords_follow_platform() {
        let mut ctrl_c = ShortcutKeyEvent::new("c");
        ctrl_c.ctrlKey = true;
        assert!(!terminal_passes_chord_to_pty(&ctrl_c, "toggleTerminal", true));
        assert!(!terminal_passes_chord_to_pty(&ctrl_c, "nextPanelTab", true));
        assert!(terminal_passes_chord_to_pty(&ctrl_c, "newSession", true));
        assert!(terminal_passes_chord_to_pty(&ctrl_c, "newSession", false));

        let mut ctrl_meta = ShortcutKeyEvent::new("c");
        ctrl_meta.ctrlKey = true;
        ctrl_meta.metaKey = true;
        assert!(!terminal_passes_chord_to_pty(&ctrl_meta, "newSession", true));
        let mut ctrl_alt = ShortcutKeyEvent::new("c");
        ctrl_alt.ctrlKey = true;
        ctrl_alt.altKey = true;
        assert!(!terminal_passes_chord_to_pty(&ctrl_alt, "newSession", true));

        assert!(is_terminal_copy_chord(&ctrl_c, false, false));
        assert!(!is_terminal_copy_chord(&ctrl_c, true, true));
        let mut meta_k = ShortcutKeyEvent::new("k");
        meta_k.metaKey = true;
        assert!(is_terminal_clear_chord(&meta_k, true, true));
        assert!(!is_terminal_clear_chord(&meta_k, false, false));
    }

    #[core::prelude::v1::test]
    fn shortcut_actions_cover_every_id() {
        assert_eq!(shortcut_actions(false).len(), SHORTCUT_ACTION_IDS.len());
        for id in SHORTCUT_ACTION_IDS {
            assert!(shortcut_action_by_id(id, false).is_some(), "missing {id}");
        }
        assert_eq!(shortcut_action_by_id("navigateBack", false).unwrap().defaultBinding, Some("alt+arrowleft"));
        assert_eq!(shortcut_action_by_id("navigateBack", true).unwrap().defaultBinding, Some("mod+["));
        assert_eq!(shortcut_action_by_id("navigateForward", true).unwrap().defaultBinding, Some("mod+]"));
        let send = shortcut_action_by_id("composer.send", false).unwrap();
        assert_eq!(send.extraBindings.to_vec(), vec!["mod+enter", "ctrl+enter"]);
        assert_eq!(send.scope, ShortcutScope::Composer);
        assert!(shortcut_action_by_id("archiveSession", false).unwrap().requiresSession);
        assert_eq!(shortcut_action_by_id("nope", false), None);
    }
}
