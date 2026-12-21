//! Port of `packages/app-client/src/contracts.ts` (239 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::api::types::{
    AppEvent, AppSessionRatingResponse, AppSessionRatingView, TurnFileHistoryChange,
    TurnFileHistoryContent,
};
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};

pub const TS_SOURCE: &str = "packages/app-client/src/contracts.ts";
pub const TS_LINES: usize = 239;

pub const TS_FUNCTIONS: &[&str] = &[
    "setProductTracker",
    "track",
    "setComposerKeymapResolver",
    "resolveComposerBinding",
    "setSessionIntentConsumer",
    "consumeSessionIntent",
    "setPluginsShelfEventHandler",
    "notifyPluginsShelfEvent",
    "registerArchivedSettingsOpener",
    "openArchivedSettings",
    "registerModelPickerOpener",
    "openModelPicker",
    "registerWorktreeOpener",
    "openWorktrees",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("LatestNotifyToolCallIdKey", "const"),
    ("NotifyUserEnabledKey", "const"),
    ("ProductTracker", "interface"),
    ("OperationFailureOptions", "interface"),
    ("OperationFailureReporter", "type"),
    ("noopProductTracker", "const"),
    ("setProductTracker", "function"),
    ("track", "function"),
    ("PinScrollKey", "const"),
    ("ResolveAgentTaskIdKey", "const"),
    ("ResolveAgentModelKey", "const"),
    ("ResolveAgentTaskStateKey", "const"),
    ("ResolveDetachableTaskKey", "const"),
    ("ResolveSwarmMembersKey", "const"),
    ("ModelDisplayKey", "const"),
    ("TurnFileChangesResult", "type"),
    ("FetchTurnFileChanges", "interface"),
    ("FetchTurnFileChangesKey", "const"),
    ("FetchTurnFileContentKey", "const"),
    ("SubagentEffortKey", "const"),
    ("OpenInAppEntry", "interface"),
    ("OpenInService", "interface"),
    ("OpenInServiceKey", "const"),
    ("SessionRatingBinding", "interface"),
    ("SessionRatingKey", "const"),
    ("SelectionContextMenuKey", "const"),
    ("ComposerKeymapAction", "type"),
    ("ComposerKeyBinding", "interface"),
    ("ComposerKeymapContext", "interface"),
    ("ComposerKeymapResolver", "type"),
    ("setComposerKeymapResolver", "function"),
    ("resolveComposerBinding", "function"),
    ("RevealInFolder", "type"),
    ("RevealInFolderKey", "const"),
    ("InsertPathMentionKey", "const"),
    ("OpenWithDefaultAppKey", "const"),
    ("PickPluginPath", "type"),
    ("PickPluginPathKey", "const"),
    ("SessionCreatedSource", "type"),
    ("setSessionIntentConsumer", "function"),
    ("consumeSessionIntent", "function"),
    ("PluginsShelfEvent", "type"),
    ("setPluginsShelfEventHandler", "function"),
    ("notifyPluginsShelfEvent", "function"),
    ("registerArchivedSettingsOpener", "function"),
    ("openArchivedSettings", "function"),
    ("registerModelPickerOpener", "function"),
    ("openModelPicker", "function"),
    ("registerWorktreeOpener", "function"),
    ("openWorktrees", "function"),
];

pub const LatestNotifyToolCallIdKey: &str = "latestNotifyToolCallId";
pub const NotifyUserEnabledKey: &str = "notifyUserEnabled";
pub const PinScrollKey: &str = "pinScroll";
pub const ResolveAgentTaskIdKey: &str = "resolveAgentTaskId";
pub const ResolveAgentModelKey: &str = "resolveAgentModel";
pub const ResolveAgentTaskStateKey: &str = "resolveAgentTaskState";
pub const ResolveDetachableTaskKey: &str = "resolveDetachableTask";
pub const ResolveSwarmMembersKey: &str = "resolveSwarmMembers";
pub const ModelDisplayKey: &str = "modelDisplay";
pub const FetchTurnFileChangesKey: &str = "fetchTurnFileChanges";
pub const FetchTurnFileContentKey: &str = "fetchTurnFileContent";
pub const SubagentEffortKey: &str = "subagentEffort";
pub const OpenInServiceKey: &str = "openInService";
pub const SessionRatingKey: &str = "sessionRating";
pub const SelectionContextMenuKey: &str = "selectionContextMenu";
pub const RevealInFolderKey: &str = "revealInFolder";
pub const InsertPathMentionKey: &str = "insertPathMention";
pub const OpenWithDefaultAppKey: &str = "openWithDefaultApp";
pub const PickPluginPathKey: &str = "pickPluginPath";

pub trait ProductTracker: Send + Sync {
    fn track(&self, event: &str, payload: Option<&Value>);
}

pub struct NoopProductTracker;
impl ProductTracker for NoopProductTracker {
    fn track(&self, _: &str, _: Option<&Value>) {}
}

pub fn noop_product_tracker() -> Arc<dyn ProductTracker> {
    Arc::new(NoopProductTracker)
}

fn product_tracker_cell() -> &'static Mutex<Option<Arc<dyn ProductTracker>>> {
    static CELL: OnceLock<Mutex<Option<Arc<dyn ProductTracker>>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_product_tracker(tracker: Arc<dyn ProductTracker>) {
    *product_tracker_cell().lock().unwrap() = Some(tracker);
}

/// Serializes tests that swap the global product tracker (it is process-wide),
/// shared with the desktop track/telemetry suites through the same lock.
#[cfg(test)]
pub fn product_tracker_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

pub fn track(event: &str, payload: Option<&Value>) {
    let tracker = product_tracker_cell().lock().unwrap().clone();
    if let Some(tracker) = tracker {
        tracker.track(event, payload);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OperationFailureOptions {
    pub title: Option<String>,
    pub message: Option<String>,
    pub sessionId: Option<String>,
}

pub type OperationFailureReporter = Arc<
    dyn Fn(&str, &DaemonErrorValue, Option<&OperationFailureOptions>) + Send + Sync + 'static,
>;

pub type DaemonErrorValue = Value;

#[derive(Clone, Debug, PartialEq)]
pub enum TurnFileChangesResult {
    Changes(Vec<TurnFileHistoryChange>),
    Undefined,
    Cancelled,
}

impl Default for TurnFileChangesResult {
    fn default() -> Self {
        Self::Undefined
    }
}

pub trait FetchTurnFileChanges: Send + Sync {
    fn call(&self, turn_id: f64) -> TurnFileChangesResult;
    fn get_signal(&self) -> Option<Value>;
    fn peek(&self, _turn_id: f64) -> Option<TurnFileChangesResult> {
        None
    }
}

pub type FetchTurnFileContent = Arc<
    dyn Fn(f64, &str, &str, Option<&str>) -> Option<TurnFileHistoryContent> + Send + Sync,
>;

pub type SubagentEffortResolver = Arc<dyn Fn(Option<&str>) -> Option<String> + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenInAppEntry {
    pub id: String,
    pub label: String,
    pub preferred: Option<bool>,
}

pub trait OpenInService: Send + Sync {
    fn catalog(
        &self,
        kind: Option<&str>,
        file_path: Option<&str>,
    ) -> Result<Vec<OpenInAppEntry>, String>;
    fn open(&self, app_id: &str, path: &str, line: Option<f64>) -> Result<bool, String>;
    fn icon(&self, app_id: &str) -> String;
}

pub trait SessionRatingBinding: Send + Sync {
    fn view(&self, session_id: &str) -> AppSessionRatingView;
    fn shown(&self, session_id: &str, appearance_id: &str);
    fn select(&self, session_id: &str, appearance_id: &str, response: AppSessionRatingResponse);
    fn undo(&self, session_id: &str, appearance_id: &str);
}

pub type SelectionContextMenu = Arc<dyn Fn(&str) + Send + Sync>;
pub type RevealInFolder = Arc<dyn Fn(&str) -> bool + Send + Sync>;
pub type InsertPathMention = Arc<dyn Fn(&str, &str) + Send + Sync>;
pub type PickPluginPath = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

pub type ComposerKeymapAction = String;
pub const COMPOSER_KEYMAP_ACTION_VALUES: &[&str] = &["send", "newline", "swallow"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyboardEvent {
    pub key: String,
    pub shiftKey: bool,
    pub metaKey: bool,
    pub ctrlKey: bool,
    pub altKey: bool,
}

pub trait ComposerKeyBinding: Send + Sync {
    fn matches(&self, e: &KeyboardEvent) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ComposerKeymapContext {
    pub expanded: bool,
}

pub type ComposerKeymapResolver = Arc<
    dyn Fn(&str, &ComposerKeymapContext) -> Option<Arc<dyn ComposerKeyBinding>> + Send + Sync,
>;

struct PredicateBinding {
    predicate: Box<dyn Fn(&KeyboardEvent) -> bool + Send + Sync>,
}

impl ComposerKeyBinding for PredicateBinding {
    fn matches(&self, e: &KeyboardEvent) -> bool {
        (self.predicate)(e)
    }
}

pub fn default_composer_keymap_resolver(
    action: &str,
    ctx: &ComposerKeymapContext,
) -> Option<Arc<dyn ComposerKeyBinding>> {
    if action == "newline" {
        return Some(Arc::new(PredicateBinding {
            predicate: Box::new(|e| {
                e.key == "Enter" && e.shiftKey && !e.metaKey && !e.ctrlKey && !e.altKey
            }),
        }));
    }
    if action == "send" {
        let expanded = ctx.expanded;
        return Some(Arc::new(PredicateBinding {
            predicate: Box::new(move |e| {
                e.key == "Enter"
                    && !e.shiftKey
                    && !e.altKey
                    && (e.metaKey || e.ctrlKey || !expanded)
            }),
        }));
    }
    None
}

fn composer_resolver_cell() -> &'static Mutex<Option<ComposerKeymapResolver>> {
    static CELL: OnceLock<Mutex<Option<ComposerKeymapResolver>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_composer_keymap_resolver(resolver: Option<ComposerKeymapResolver>) {
    *composer_resolver_cell().lock().unwrap() = resolver;
}

pub fn resolve_composer_binding(
    action: &str,
    ctx: &ComposerKeymapContext,
) -> Option<Arc<dyn ComposerKeyBinding>> {
    let resolver = composer_resolver_cell().lock().unwrap().clone();
    match resolver {
        Some(resolver) => resolver(action, ctx),
        None => default_composer_keymap_resolver(action, ctx),
    }
}

pub type SessionCreatedSource = String;
pub const SESSION_CREATED_SOURCE_VALUES: &[&str] = &[
    "sidebar",
    "shortcut",
    "menu",
    "jump_list",
    "tray",
    "notification",
    "search",
    "slash_command",
    "mention",
    "deep_link",
];

pub type SessionIntentConsumer =
    Arc<dyn Fn(&str) -> SessionCreatedSource + Send + Sync + 'static>;

fn session_intent_cell() -> &'static Mutex<Option<SessionIntentConsumer>> {
    static CELL: OnceLock<Mutex<Option<SessionIntentConsumer>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_session_intent_consumer(consumer: Option<SessionIntentConsumer>) {
    *session_intent_cell().lock().unwrap() = consumer;
}

pub fn consume_session_intent(fallback: &str) -> SessionCreatedSource {
    let consumer = session_intent_cell().lock().unwrap().clone();
    match consumer {
        Some(consumer) => consumer(fallback),
        None => fallback.to_string(),
    }
}

pub type PluginsShelfEvent = AppEvent;
pub type PluginsShelfEventHandler = Arc<dyn Fn(&PluginsShelfEvent) + Send + Sync>;

fn plugins_shelf_handler_cell() -> &'static Mutex<Option<PluginsShelfEventHandler>> {
    static CELL: OnceLock<Mutex<Option<PluginsShelfEventHandler>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn set_plugins_shelf_event_handler(handler: Option<PluginsShelfEventHandler>) {
    *plugins_shelf_handler_cell().lock().unwrap() = handler;
}

pub fn notify_plugins_shelf_event(event: &PluginsShelfEvent) -> bool {
    let handler = plugins_shelf_handler_cell().lock().unwrap().clone();
    match handler {
        None => false,
        Some(handler) => {
            handler(event);
            true
        }
    }
}

pub type ArchivedSettingsOpener = Arc<dyn Fn() + Send + Sync>;

fn archived_settings_cell() -> &'static Mutex<Option<ArchivedSettingsOpener>> {
    static CELL: OnceLock<Mutex<Option<ArchivedSettingsOpener>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn register_archived_settings_opener(opener: ArchivedSettingsOpener) {
    *archived_settings_cell().lock().unwrap() = Some(opener);
}

pub fn open_archived_settings() {
    let opener = archived_settings_cell().lock().unwrap().clone();
    if let Some(opener) = opener {
        opener();
    }
}

pub type ModelPickerOpener = Arc<dyn Fn(Option<&str>) + Send + Sync>;

fn model_picker_cell() -> &'static Mutex<Option<ModelPickerOpener>> {
    static CELL: OnceLock<Mutex<Option<ModelPickerOpener>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn register_model_picker_opener(opener: ModelPickerOpener) {
    *model_picker_cell().lock().unwrap() = Some(opener);
}

pub fn open_model_picker(session_id: Option<&str>) {
    let opener = model_picker_cell().lock().unwrap().clone();
    if let Some(opener) = opener {
        opener(session_id);
    }
}

pub type WorktreeOpener = Arc<dyn Fn(&str) + Send + Sync>;

fn worktree_opener_cell() -> &'static Mutex<Option<WorktreeOpener>> {
    static CELL: OnceLock<Mutex<Option<WorktreeOpener>>> = OnceLock::new();
    CELL.get_or_init(|| Mutex::new(None))
}

pub fn register_worktree_opener(opener: Option<WorktreeOpener>) {
    *worktree_opener_cell().lock().unwrap() = opener;
}

pub fn open_worktrees(workspace_id: &str) {
    let opener = worktree_opener_cell().lock().unwrap().clone();
    if let Some(opener) = opener {
        opener(workspace_id);
    }
}

pub fn setProductTracker(tracker: Arc<dyn ProductTracker>) {
    set_product_tracker(tracker);
}
pub fn setComposerKeymapResolver(resolver: Option<ComposerKeymapResolver>) {
    set_composer_keymap_resolver(resolver);
}
pub fn resolveComposerBinding(
    action: &str,
    ctx: &ComposerKeymapContext,
) -> Option<Arc<dyn ComposerKeyBinding>> {
    resolve_composer_binding(action, ctx)
}
pub fn setSessionIntentConsumer(consumer: Option<SessionIntentConsumer>) {
    set_session_intent_consumer(consumer);
}
pub fn consumeSessionIntent(fallback: &str) -> SessionCreatedSource {
    consume_session_intent(fallback)
}
pub fn setPluginsShelfEventHandler(handler: Option<PluginsShelfEventHandler>) {
    set_plugins_shelf_event_handler(handler);
}
pub fn notifyPluginsShelfEvent(event: &PluginsShelfEvent) -> bool {
    notify_plugins_shelf_event(event)
}
pub fn registerArchivedSettingsOpener(opener: ArchivedSettingsOpener) {
    register_archived_settings_opener(opener);
}
pub fn openArchivedSettings() {
    open_archived_settings();
}
pub fn registerModelPickerOpener(opener: ModelPickerOpener) {
    register_model_picker_opener(opener);
}
pub fn openModelPicker(session_id: Option<&str>) {
    open_model_picker(session_id);
}
pub fn registerWorktreeOpener(opener: Option<WorktreeOpener>) {
    register_worktree_opener(opener);
}
pub fn openWorktrees(workspace_id: &str) {
    open_worktrees(workspace_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct RecordingTracker(Arc<AtomicUsize>);
    impl ProductTracker for RecordingTracker {
        fn track(&self, event: &str, payload: Option<&Value>) {
            if event == "hello" && payload.and_then(|p| p.get("n")) == Some(&json!(1)) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }

    #[core::prelude::v1::test]
    fn tracks_events_and_uses_default_keymap() {
        let _tracker_guard = super::product_tracker_test_lock();
        let count = Arc::new(AtomicUsize::new(0));
        set_product_tracker(Arc::new(RecordingTracker(count.clone())));
        track("hello", Some(&json!({"n": 1})));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        let send_ctx = ComposerKeymapContext { expanded: false };
        let send = resolve_composer_binding("send", &send_ctx).unwrap();
        assert!(send.matches(&KeyboardEvent {
            key: "Enter".into(),
            ..Default::default()
        }));
        assert!(!send.matches(&KeyboardEvent {
            key: "Enter".into(),
            shiftKey: true,
            ..Default::default()
        }));
        let expanded = ComposerKeymapContext { expanded: true };
        let send = resolve_composer_binding("send", &expanded).unwrap();
        assert!(!send.matches(&KeyboardEvent {
            key: "Enter".into(),
            ..Default::default()
        }));
        assert!(send.matches(&KeyboardEvent {
            key: "Enter".into(),
            ctrlKey: true,
            ..Default::default()
        }));
        let newline = resolve_composer_binding("newline", &send_ctx).unwrap();
        assert!(newline.matches(&KeyboardEvent {
            key: "Enter".into(),
            shiftKey: true,
            ..Default::default()
        }));
        assert!(resolve_composer_binding("swallow", &send_ctx).is_none());
        set_composer_keymap_resolver(Some(Arc::new(|_, _| None)));
        assert!(resolve_composer_binding("send", &send_ctx).is_none());
        set_composer_keymap_resolver(None);
        assert!(resolve_composer_binding("send", &send_ctx).is_some());
    }

    #[core::prelude::v1::test]
    fn registries_consume_intent_and_open_targets() {
        assert_eq!(consume_session_intent("sidebar"), "sidebar");
        set_session_intent_consumer(Some(Arc::new(|fallback| {
            if fallback == "menu" { "shortcut".into() } else { fallback.into() }
        })));
        assert_eq!(consume_session_intent("menu"), "shortcut");
        assert_eq!(consume_session_intent("tray"), "tray");
        set_session_intent_consumer(None);

        let opened = Arc::new(Mutex::new(Vec::<String>::new()));
        let o = opened.clone();
        register_worktree_opener(Some(Arc::new(move |id| {
            o.lock().unwrap().push(format!("wt:{id}"));
        })));
        open_worktrees("w1");
        let o = opened.clone();
        register_model_picker_opener(Arc::new(move |sid| {
            o.lock().unwrap().push(format!("picker:{sid:?}"));
        }));
        open_model_picker(Some("s1"));
        open_model_picker(None);
        let o = opened.clone();
        register_archived_settings_opener(Arc::new(move || {
            o.lock().unwrap().push("archived".into());
        }));
        open_archived_settings();
        assert_eq!(
            opened.lock().unwrap().as_slice(),
            ["wt:w1", "picker:Some(\"s1\")", "picker:None", "archived"]
        );
        register_worktree_opener(None);
        open_worktrees("w2");
        assert_eq!(opened.lock().unwrap().len(), 4);

        assert!(!notify_plugins_shelf_event(&json!({"type": "pluginsChanged"})));
        let seen = Arc::new(AtomicUsize::new(0));
        let s = seen.clone();
        set_plugins_shelf_event_handler(Some(Arc::new(move |_| {
            s.fetch_add(1, Ordering::SeqCst);
        })));
        assert!(notify_plugins_shelf_event(&json!({"type": "pluginsChanged"})));
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        set_plugins_shelf_event_handler(None);
    }
}