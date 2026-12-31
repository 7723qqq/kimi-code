//! Port of `apps/desktop/src/main/browser/browser-automation.ts` (936 lines).
//!
//! The TS module is the agent-facing entry point of the built-in browser. It
//! resolves control ownership, dispatches one `kimi.browser/1.0.0` operation
//! to the browser view/page helpers, and folds pending dialogs, notices and
//! handled records into the result under an output budget.
//!
//! Electron-bound pieces are injectable: [`BrowserAutomationHost`] is the
//! window/renderer channel, the browser view and page surfaces, the dialog
//! registry and the module-level environment (session context store, clock,
//! preferences, filesystem facts). Every decision the TS module makes is
//! implemented in this file on top of that trait.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::apps::desktop::src::backend::browser::browser_tool_output::format_browser_tool_result;
use crate::apps::desktop::src::main::browser::activity::{
    browser_activity_for, browser_operation_acts, BrowserActivity,
};
use crate::apps::desktop::src::main::browser::browser_annotations::is_browser_annotation_picking;
use crate::apps::desktop::src::main::browser::browser_control_ownership::{
    browser_control_ownership, BrowserControlError, BrowserControlErrorCode,
};
use crate::apps::desktop::src::main::browser::browser_data::{
    download_entry_to_value, history_to_value, BrowserDataSnapshot, BrowserDownloadEntry,
    BrowserPreferences,
};
use crate::apps::desktop::src::main::browser::browser_input::BrowserInputError;
use crate::apps::desktop::src::main::browser::browser_page::{BrowserPageError, BrowserPageInfo};
use crate::apps::desktop::src::main::browser::read_cache::{BrowserErrorCode, BrowserReadError};
use crate::apps::desktop::src::main::browser::browser_sites::get_browser_permission_requests;
use crate::apps::desktop::src::main::browser::upload_policy::{
    file_upload_needs_approval, BrowserUploadContext, BrowserUploadDecision, BrowserUploadPermissionMode,
};
use crate::apps::desktop::src::main::browser::browser_wait::BrowserWaitError;
use crate::apps::desktop::src::main::ipc::ipc_channels::BROWSERAUTOMATIONUIREQUEST;
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserWaitEvidence, BrowserWaitResult, BROWSER_AUTOMATION_PROTOCOL, BROWSER_LOCAL_FILE_REFUSAL,
};
use crate::apps::desktop::src::shared::browser_automation_ui::{as_browser_ui_response, BrowserUiCommand, BrowserUiResponse, BrowserUiState};
use crate::apps::desktop::src::shared::browser_dialogs::BrowserPageDialog;
use crate::apps::desktop::src::shared::browser_run::{same_browser_subagent_run, BrowserController, BrowserSubagentRun};
use crate::apps::desktop::src::shared::browser_search::{browser_search_url, BrowserSearchEngine};
use crate::apps::desktop::src::shared::browser_sites::{BrowserPermissionRequest, BrowserSitePermission};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-automation.ts";
pub const TS_LINES: usize = 936;

pub const TS_FUNCTIONS: &[&str] = &[
    "attachBrowserAutomationWindow",
    "isBrowserAutomationRenderer",
    "handleBrowserUiResponse",
    "isAgentLocalFileAddress",
    "runBrowserAutomation",
    "fitPendingDialog",
    "collectBrowserDialogReminder",
    "forgetSessionBrowserDialogs",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("BrowserDialogReminder", "interface"),
    ("BrowserAutomationError", "class"),
    ("attachBrowserAutomationWindow", "function"),
    ("isBrowserAutomationRenderer", "function"),
    ("handleBrowserUiResponse", "function"),
    ("isAgentLocalFileAddress", "function"),
    ("runBrowserAutomation", "function"),
    ("fitPendingDialog", "function"),
    ("collectBrowserDialogReminder", "function"),
    ("forgetSessionBrowserDialogs", "function"),
];

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const UI_REQUEST_TIMEOUT_MS: f64 = 5_000.0;
pub const EVENT_OUTPUT_MIN: usize = 2_048;
pub const EVENT_OUTPUT_MAX: usize = 8_000;
pub const UPLOAD_APPROVAL_TIMEOUT_MS: f64 = 600_000.0;
/// Reminder tab headers slice the title and URL to these lengths.
pub const STATE_TITLE_MAX: usize = 200;
pub const STATE_URL_MAX: usize = 512;
/// `MAX_IMAGE_EDGE_PX` (agent-core-v2 `image-compress.ts`), the default edge.
pub const MAX_IMAGE_EDGE_PX: f64 = 2000.0;

pub const LEAVE_PENDING_MESSAGE: &str = "The page asked to confirm leaving, so the navigation did not happen yet and the current page is unchanged. A beforeunload dialog is pending: page.dialog.respond with accept:true leaves and repeats the navigation, accept:false stays. The page may have unsaved changes; ask the user if unsure.";

pub const NAVIGATION_UNDETERMINED_MESSAGE: &str = "The navigation did not start or get refused in time, so it is unknown whether the page changed; the page may still be running a slow beforeunload handler. Check the tab with tab.get_state or tab.wait_for_load before acting on the page.";

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// `BrowserAutomationError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserAutomationError {
    pub code: BrowserErrorCode,
    pub message: String,
    pub retryable: bool,
}

impl BrowserAutomationError {
    pub fn new(code: BrowserErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), retryable: false }
    }

    pub fn retryable(code: BrowserErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), retryable: true }
    }
}

impl std::fmt::Display for BrowserAutomationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BrowserAutomationError {}

/// Every rejection `failure()` classifies.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserAutomationFailure {
    Automation(BrowserAutomationError),
    Control(BrowserControlError),
    Read(BrowserReadError),
    Page(BrowserPageError),
    Input(BrowserInputError),
    Wait(BrowserWaitError),
    /// A plain `Error` or string rejection.
    Other(String),
}

/// The typed browser code of a wire name, for errors that carry one as text.
pub fn error_code_from_str(code: &str) -> Option<BrowserErrorCode> {
    BrowserErrorCode::all().into_iter().find(|candidate| candidate.as_str() == code)
}

impl BrowserAutomationFailure {
    pub fn code(&self) -> Option<BrowserErrorCode> {
        match self {
            Self::Automation(error) => Some(error.code),
            Self::Control(error) => Some(match error.code {
                BrowserControlErrorCode::BrowserUserTakeover => BrowserErrorCode::BrowserUserTakeover,
                BrowserControlErrorCode::BrowserSubagentUnavailable => BrowserErrorCode::BrowserSubagentUnavailable,
                BrowserControlErrorCode::PageNotReady => BrowserErrorCode::PageNotReady,
                BrowserControlErrorCode::TabNotActive => BrowserErrorCode::TabNotActive,
            }),
            Self::Read(error) => Some(error.code),
            Self::Page(error) => error_code_from_str(&error.code),
            Self::Input(error) => error_code_from_str(error.code),
            Self::Wait(error) => Some(error.code()),
            Self::Other(_) => None,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Automation(error) => error.message.clone(),
            Self::Control(error) => error.message.clone(),
            Self::Read(error) => error.message.clone(),
            Self::Page(error) => error.message.clone(),
            Self::Input(error) => error.message.clone(),
            Self::Wait(error) => error.message().to_string(),
            Self::Other(message) => message.clone(),
        }
    }

    /// `lastObserved` of a wait timeout.
    pub fn last_observed(&self) -> Option<BrowserWaitEvidence> {
        match self {
            Self::Wait(error) => Some(error.last_observed.clone()),
            _ => None,
        }
    }
}

impl std::fmt::Display for BrowserAutomationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

impl std::error::Error for BrowserAutomationFailure {}

impl From<BrowserAutomationError> for BrowserAutomationFailure {
    fn from(error: BrowserAutomationError) -> Self {
        Self::Automation(error)
    }
}

impl From<BrowserControlError> for BrowserAutomationFailure {
    fn from(error: BrowserControlError) -> Self {
        Self::Control(error)
    }
}

impl From<BrowserReadError> for BrowserAutomationFailure {
    fn from(error: BrowserReadError) -> Self {
        Self::Read(error)
    }
}

impl From<BrowserPageError> for BrowserAutomationFailure {
    fn from(error: BrowserPageError) -> Self {
        Self::Page(error)
    }
}

impl From<BrowserInputError> for BrowserAutomationFailure {
    fn from(error: BrowserInputError) -> Self {
        Self::Input(error)
    }
}

impl From<BrowserWaitError> for BrowserAutomationFailure {
    fn from(error: BrowserWaitError) -> Self {
        Self::Wait(error)
    }
}

// ---------------------------------------------------------------------------
// Abort signals
// ---------------------------------------------------------------------------

/// `AbortSignal` as the automation reads it.
pub trait AutomationAbortSignal {
    fn aborted(&self) -> bool;
}

/// The `stop` controller of one run.
#[derive(Clone, Debug, Default)]
pub struct AutomationStop {
    aborted: Rc<Cell<bool>>,
}

impl AutomationStop {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn abort(&self) {
        self.aborted.set(true);
    }
}

impl AutomationAbortSignal for AutomationStop {
    fn aborted(&self) -> bool {
        self.aborted.get()
    }
}

/// `AbortSignal.any([signal, stop.signal])`.
pub struct OperationAbortSignal<'a> {
    pub external: Option<&'a dyn AutomationAbortSignal>,
    pub stop: AutomationStop,
}

impl AutomationAbortSignal for OperationAbortSignal<'_> {
    fn aborted(&self) -> bool {
        self.stop.aborted() || self.external.map(|signal| signal.aborted()).unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// UI request channel
// ---------------------------------------------------------------------------

/// Minimal `WebContents` identity of the renderer that sent a UI response.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserRendererContents {
    pub id: i64,
}

/// The command or cancel message sent on `browserAutomationUiRequest`.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserUiDirective {
    Command(BrowserUiCommand),
    Cancel,
}

/// The payload sent on `IPC.browserAutomationUiRequest`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserUiRequestMessage {
    pub request_id: u64,
    pub directive: BrowserUiDirective,
    pub session_id: Option<String>,
    pub controller: Option<BrowserController>,
}

pub fn browser_controller_to_value(controller: &BrowserController) -> Value {
    let mut object = serde_json::Map::new();
    object.insert(
        "run".into(),
        json!({
            "agentId": controller.run.agent_id,
            "generation": controller.run.generation,
            "turnId": controller.run.turn_id,
        }),
    );
    if let Some(profile) = &controller.profile {
        object.insert("profile".into(), json!(profile));
    }
    if let Some(description) = &controller.description {
        object.insert("description".into(), json!(description));
    }
    Value::Object(object)
}

pub fn browser_ui_command_to_value(command: &BrowserUiCommand) -> Value {
    match command {
        BrowserUiCommand::GetState => json!({ "action": "get_state" }),
        BrowserUiCommand::ActivatePanel => json!({ "action": "activate_panel" }),
        BrowserUiCommand::CreateTab => json!({ "action": "create_tab" }),
        BrowserUiCommand::ReleaseTab { tab_id, expected_lease_id } => {
            json!({ "action": "release_tab", "tabId": tab_id, "expectedLeaseId": expected_lease_id })
        }
        BrowserUiCommand::ActivateTab { tab_id } => json!({ "action": "activate_tab", "tabId": tab_id }),
        BrowserUiCommand::SwitchTab { tab_id } => json!({ "action": "switch_tab", "tabId": tab_id }),
        BrowserUiCommand::CloseTab { tab_id, expected_lease_id } => {
            json!({ "action": "close_tab", "tabId": tab_id, "expectedLeaseId": expected_lease_id })
        }
    }
}

impl BrowserUiRequestMessage {
    /// The serialized payload; `controller` keeps only its defined fields.
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("requestId".into(), json!(self.request_id));
        match &self.directive {
            BrowserUiDirective::Command(command) => {
                object.insert("command".into(), browser_ui_command_to_value(command));
            }
            BrowserUiDirective::Cancel => {
                object.insert("cancel".into(), Value::Bool(true));
            }
        }
        if let Some(session_id) = &self.session_id {
            object.insert("sessionId".into(), json!(session_id));
        }
        if let Some(controller) = &self.controller {
            object.insert("controller".into(), browser_controller_to_value(controller));
        }
        Value::Object(object)
    }
}

/// What awaiting one UI request observed.
#[derive(Clone, Debug, PartialEq)]
pub enum UiRequestOutcome {
    Responded(BrowserUiResponse),
    TimedOut,
    Aborted,
}

// ---------------------------------------------------------------------------
// Browser snapshots
// ---------------------------------------------------------------------------

/// The `BrowserState` fields joined with the tab identity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserTabSnapshot {
    pub tabId: String,
    pub browserId: String,
    pub active: bool,
    pub visible: bool,
    pub generation: f64,
    pub url: String,
    pub urlTruncated: Option<bool>,
    pub title: String,
    pub favicon: Option<String>,
    pub zoomFactor: Option<f64>,
    pub emulateFocus: Option<bool>,
    pub device: Option<Value>,
    pub muted: Option<bool>,
    pub renderable: Option<bool>,
    pub loading: bool,
    pub canGoBack: bool,
    pub canGoForward: bool,
    pub error: Option<String>,
}

impl BrowserTabSnapshot {
    /// The serialized snapshot; `undefined` fields are omitted.
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("tabId".into(), json!(self.tabId));
        object.insert("browserId".into(), json!(self.browserId));
        object.insert("active".into(), json!(self.active));
        object.insert("visible".into(), json!(self.visible));
        object.insert("generation".into(), json!(self.generation));
        object.insert("url".into(), json!(self.url));
        if let Some(flag) = self.urlTruncated {
            object.insert("urlTruncated".into(), json!(flag));
        }
        object.insert("title".into(), json!(self.title));
        if let Some(favicon) = &self.favicon {
            object.insert("favicon".into(), json!(favicon));
        }
        if let Some(zoom) = self.zoomFactor {
            object.insert("zoomFactor".into(), json!(zoom));
        }
        if let Some(flag) = self.emulateFocus {
            object.insert("emulateFocus".into(), json!(flag));
        }
        if let Some(device) = &self.device {
            object.insert("device".into(), device.clone());
        }
        if let Some(flag) = self.muted {
            object.insert("muted".into(), json!(flag));
        }
        if let Some(flag) = self.renderable {
            object.insert("renderable".into(), json!(flag));
        }
        object.insert("loading".into(), json!(self.loading));
        object.insert("canGoBack".into(), json!(self.canGoBack));
        object.insert("canGoForward".into(), json!(self.canGoForward));
        if let Some(error) = &self.error {
            object.insert("error".into(), json!(error));
        }
        Value::Object(object)
    }
}

/// `{ available, panelVisible, activeTabId, visibleTabId, tabs }`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserSnapshot {
    pub available: bool,
    pub panelVisible: bool,
    pub activeTabId: Option<String>,
    pub visibleTabId: Option<String>,
    pub tabs: Vec<BrowserTabSnapshot>,
}

impl BrowserSnapshot {
    pub fn to_value(&self) -> Value {
        json!({
            "available": self.available,
            "panelVisible": self.panelVisible,
            "activeTabId": self.activeTabId,
            "visibleTabId": self.visibleTabId,
            "tabs": self.tabs.iter().map(|tab| tab.to_value()).collect::<Vec<_>>(),
        })
    }
}

/// `BrowserEntrySnapshot` of `listBrowserStates()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserStateEntry {
    pub browserId: String,
    pub state: BrowserTabSnapshot,
    pub generation: f64,
}

/// `{ url, search? }` for create_tab / tab.search / tab.navigate.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigationTarget {
    pub url: String,
    pub search: Option<BrowserSearchEngine>,
}

impl NavigationTarget {
    pub fn search_value(&self) -> Option<Value> {
        self.search.map(|engine| json!({ "engine": engine.key() }))
    }
}

/// `runBrowserHistoryNavigation` outcome flags (its two callbacks).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavigationOutcome {
    pub cancelled: bool,
    pub undetermined: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryAction {
    Back,
    Forward,
    Reload,
}

impl HistoryAction {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Reload => "reload",
        }
    }
}

/// Options of `navigateBrowser`.
pub struct NavigateOptions<'a> {
    pub validate: Option<&'a mut dyn BrowserValidateControl>,
    pub local_file: bool,
    pub on_cancelled: Option<&'a mut dyn FnMut()>,
}

impl Default for NavigateOptions<'_> {
    fn default() -> Self {
        Self { validate: None, local_file: false, on_cancelled: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigateOutcome {
    pub cancelled: bool,
    pub state: BrowserTabSnapshot,
}

/// `historyNavigation(browserId, action)`: the leave-pending message wins over
/// the undetermined one.
pub fn history_navigation_error(outcome: HistoryNavigationOutcome) -> Option<BrowserAutomationError> {
    if outcome.cancelled {
        return Some(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, LEAVE_PENDING_MESSAGE));
    }
    if outcome.undetermined {
        return Some(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, NAVIGATION_UNDETERMINED_MESSAGE));
    }
    None
}

// ---------------------------------------------------------------------------
// Dialogs
// ---------------------------------------------------------------------------

/// One opened dialog handed to `onBrowserDialogOpened`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogOpened {
    pub dialogId: String,
    pub kind: String,
}

/// `{ dialogId, kind, by }` of `answeringBrowserDialog`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnsweringBrowserDialog {
    pub dialogId: String,
    pub kind: String,
    pub by: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogRespondOutcome {
    Answered,
    NotFound,
    UserOnly,
}

impl DialogRespondOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::NotFound => "not-found",
            Self::UserOnly => "user-only",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogResponse {
    pub accept: bool,
    pub files: Option<Vec<String>>,
    pub text: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserDialogAnswerer {
    Agent,
    User,
}

impl BrowserDialogAnswerer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::User => "user",
        }
    }
}

/// `onAnswer` of an upload approval. The registry invokes it later, with its
/// own handle; in the TS it closes over `respondBrowserDialog`.
pub trait UploadApprovalAnswer {
    fn answer(&mut self, answer: Option<&BrowserDialogResponse>, dialogs: &mut dyn BrowserDialogRegistry) -> Result<(), String>;
}

/// `BrowserDialogInput` as `respondPageDialog` fills it for an upload approval.
pub struct BrowserDialogUploadInput {
    pub browserId: String,
    pub kind: String,
    pub origin: String,
    pub files: Vec<String>,
    pub parentDialogId: String,
    pub userOnly: bool,
    pub timeoutMs: f64,
    pub onAnswer: Box<dyn UploadApprovalAnswer>,
}

/// `onAnswer` for an approved upload: the accepted files are attached as the
/// user's answer; a rejection (or no answer) is recorded as a user dismissal.
pub struct AttachApprovedFiles {
    pub dialog_id: String,
    pub files: Vec<String>,
}

impl UploadApprovalAnswer for AttachApprovedFiles {
    fn answer(&mut self, answer: Option<&BrowserDialogResponse>, dialogs: &mut dyn BrowserDialogRegistry) -> Result<(), String> {
        // TS `onAnswer`: accept attaches the files as the agent; a rejection is
        // recorded as the user's dismissal; no answer does nothing.
        match answer {
            Some(answer) if answer.accept => {
                let response = BrowserDialogResponse { accept: true, files: Some(self.files.clone()), ..answer.clone() };
                match dialogs.respond_browser_dialog(&self.dialog_id, &response, BrowserDialogAnswerer::Agent) {
                    DialogRespondOutcome::NotFound => Err("the file dialog closed before the approved files could be attached".to_string()),
                    _ => Ok(()),
                }
            }
            Some(answer) => {
                let response = BrowserDialogResponse { accept: false, ..answer.clone() };
                dialogs.respond_browser_dialog(&self.dialog_id, &response, BrowserDialogAnswerer::User);
                Ok(())
            }
            None => Ok(()),
        }
    }
}

/// The `respondBrowserDialog` half the approval answer uses.
pub trait BrowserDialogRegistry {
    fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome;
}

/// `interrupt(dialog)` listener: records the first blocking dialog and aborts.
pub struct InterruptOnBlockingDialog {
    pub slot: InterruptSlot,
    pub stop: AutomationStop,
}

impl BrowserDialogOpenListener for InterruptOnBlockingDialog {
    fn dialog_opened(&mut self, dialog: &BrowserDialogOpened, is_blocking: bool) {
        if !is_blocking {
            return;
        }
        let mut slot = self.slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(dialog.clone());
            self.stop.abort();
        }
    }
}

pub type InterruptSlot = Rc<RefCell<Option<BrowserDialogOpened>>>;

/// A dialog listener registered by `onBrowserDialogOpened`. `is_blocking` is
/// the TS check `blockingBrowserDialogs(id).some(item => item.dialogId === dialog.dialogId)`,
/// evaluated by the registry when the dialog opens.
pub trait BrowserDialogOpenListener {
    fn dialog_opened(&mut self, dialog: &BrowserDialogOpened, is_blocking: bool);
}

/// `takeBrowserDialogReminder(tabs, fits)` budget hooks.
pub trait ReminderFits {
    fn fits_pending(&mut self, dialog: &Value) -> Option<Value>;
    fn fits_handled(&mut self, record: &Value) -> bool;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeBrowserDialogReminderResult {
    pub pendingDialogs: Vec<Value>,
    pub handledDialogs: Vec<Value>,
    pub more: bool,
}

// ---------------------------------------------------------------------------
// Run results
// ---------------------------------------------------------------------------

/// A `BrowserRunResult` field set; `None` fields are absent from the object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserRunFields {
    pub error: Option<BrowserRunError>,
    pub click: Option<Value>,
    pub history: Option<Vec<Value>>,
    pub downloads: Option<Vec<Value>>,
    pub deviceProfiles: Option<Value>,
    pub browser: Option<BrowserSnapshot>,
    pub tab: Option<BrowserTabSnapshot>,
    pub visual: Option<Value>,
    pub crop: Option<Value>,
    pub elements: Option<Value>,
    pub text: Option<Value>,
    pub wait: Option<BrowserWaitResult>,
    pub search: Option<Value>,
    pub pendingDialogs: Option<Vec<Value>>,
    pub handledDialogs: Option<Vec<Value>>,
    pub dialog: Option<Value>,
    pub notices: Option<Vec<String>>,
    pub receipt: Option<String>,
}

impl BrowserRunFields {
    pub fn tab(tab: BrowserTabSnapshot) -> Self {
        Self { tab: Some(tab), ..Self::default() }
    }

    pub fn browser(browser: BrowserSnapshot) -> Self {
        Self { browser: Some(browser), ..Self::default() }
    }

    pub fn notices(notices: Vec<String>) -> Self {
        Self { notices: Some(notices), ..Self::default() }
    }

    /// The object the fields serialize to (without `ok`/`operation`/`error`).
    pub fn to_map(&self) -> serde_json::Map<String, Value> {
        let mut object = serde_json::Map::new();
        if let Some(value) = &self.error {
            object.insert("error".into(), value.to_value());
        }
        if let Some(value) = &self.click {
            object.insert("click".into(), value.clone());
        }
        if let Some(value) = &self.history {
            object.insert("history".into(), json!(value));
        }
        if let Some(value) = &self.downloads {
            object.insert("downloads".into(), json!(value));
        }
        if let Some(value) = &self.deviceProfiles {
            object.insert("deviceProfiles".into(), value.clone());
        }
        if let Some(value) = &self.browser {
            object.insert("browser".into(), value.to_value());
        }
        if let Some(value) = &self.tab {
            object.insert("tab".into(), value.to_value());
        }
        if let Some(value) = &self.visual {
            object.insert("visual".into(), value.clone());
        }
        if let Some(value) = &self.crop {
            object.insert("crop".into(), value.clone());
        }
        if let Some(value) = &self.elements {
            object.insert("elements".into(), value.clone());
        }
        if let Some(value) = &self.text {
            object.insert("text".into(), value.clone());
        }
        if let Some(value) = &self.wait {
            object.insert(
                "wait".into(),
                json!({
                    "matched": value.matched,
                    "elapsedMs": value.elapsedMs,
                    "evidence": browser_wait_evidence_value(&value.evidence),
                }),
            );
        }
        if let Some(value) = &self.search {
            object.insert("search".into(), value.clone());
        }
        if let Some(value) = &self.pendingDialogs {
            object.insert("pendingDialogs".into(), json!(value));
        }
        if let Some(value) = &self.handledDialogs {
            object.insert("handledDialogs".into(), json!(value));
        }
        if let Some(value) = &self.dialog {
            object.insert("dialog".into(), value.clone());
        }
        if let Some(value) = &self.notices {
            object.insert("notices".into(), json!(value));
        }
        if let Some(value) = &self.receipt {
            object.insert("receipt".into(), json!(value));
        }
        object
    }
}

pub fn browser_wait_evidence_value(evidence: &BrowserWaitEvidence) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("kind".into(), evidence.kind.clone());
    object.insert("value".into(), json!(evidence.value));
    if let Some(count) = evidence.count {
        // JS prints 2 as "2", not "2.0".
        object.insert("count".into(), crate::apps::desktop::src::main::browser::browser_data::js_number_value(count));
    }
    if let Some(scan_truncated) = evidence.scanTruncated {
        object.insert("scanTruncated".into(), Value::Bool(scan_truncated));
    }
    Value::Object(object)
}

/// `{ code, message, lastObserved? }`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRunError {
    pub code: BrowserErrorCode,
    pub message: String,
    pub lastObserved: Option<BrowserWaitEvidence>,
}

impl BrowserRunError {
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("code".into(), json!(self.code.as_str()));
        object.insert("message".into(), json!(self.message));
        if let Some(last) = &self.lastObserved {
            object.insert("lastObserved".into(), browser_wait_evidence_value(last));
        }
        Value::Object(object)
    }
}

/// `BrowserRunResult`; `error` is the failure object of a rejected run.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRunResult {
    pub ok: bool,
    pub operation: String,
    pub fields: BrowserRunFields,
}

impl BrowserRunResult {
    pub fn to_value(&self) -> Value {
        let mut out = serde_json::Map::new();
        out.insert("ok".into(), json!(self.ok));
        out.insert("operation".into(), json!(self.operation));
        for (key, value) in self.fields.to_map() {
            out.insert(key, value);
        }
        Value::Object(out)
    }
}

// ---------------------------------------------------------------------------
// JavaScript-semantics helpers
// ---------------------------------------------------------------------------

/// `JSON.stringify(value).length + 1` (UTF-16 length of the compact JSON).
pub fn json_size(value: &Value) -> usize {
    serde_json::to_string(value).map(|text| text.encode_utf16().count() + 1).unwrap_or(1)
}

/// JS string length in UTF-16 code units.
pub fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JS `String.prototype.slice(start, end)` over UTF-16 code units.
pub fn js_slice(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = start.min(units.len());
    let end = end.min(units.len()).max(start);
    String::from_utf16_lossy(&units[start..end])
}

fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\u{0009}' | '\u{000A}' | '\u{000B}' | '\u{000C}' | '\u{000D}' | '\u{0020}' | '\u{00A0}' | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// JS `String.prototype.trim`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

// ---------------------------------------------------------------------------
// fitPendingDialog / summarizeUploadPaths
// ---------------------------------------------------------------------------

/// `fitPendingDialog(dialog, room)`: shrink one pending dialog into the room,
/// cutting the accept/files lists first and then message/target/origin.
pub fn fit_pending_dialog(dialog: &Value, room: isize) -> Option<Value> {
    // `json_size` already models `JSON.stringify(item).length + 1`.
    let size = |item: &Value| -> isize { json_size(item) as isize };
    if size(dialog) <= room {
        return Some(dialog.clone());
    }
    let mut shown = dialog.clone();
    let list_len = |value: &Value, field: &str| value.get(field).and_then(Value::as_array).map(Vec::len).unwrap_or(0);
    let longest = list_len(dialog, "accept").max(list_len(dialog, "files"));
    let mut keep: isize = longest as isize - 1;
    while keep >= 0 && size(&shown) > room {
        for field in ["accept", "files"] {
            let Some(list) = dialog.get(field).and_then(Value::as_array).cloned() else { continue };
            if list.len() > keep as usize {
                let mut next: Vec<Value> = list[..keep as usize].to_vec();
                next.push(json!(format!("…{} more", list.len() - keep as usize)));
                if let Some(object) = shown.as_object_mut() {
                    object.insert(field.to_string(), Value::Array(next));
                }
            }
        }
        keep -= 1;
    }
    for field in ["message", "target", "origin"] {
        let mut value: Option<String> = shown.get(field).and_then(Value::as_str).map(str::to_string);
        loop {
            let Some(current) = value.clone() else { break };
            if current.is_empty() || size(&shown) <= room {
                break;
            }
            let text = if current.ends_with('…') {
                current[..current.len() - '…'.len_utf8()].to_string()
            } else {
                current.clone()
            };
            let cut = (js_length(&text) as isize - (size(&shown) - room) - 1).max(0) as usize;
            let cut_text = js_slice(&text, 0, cut);
            value = Some(if cut_text.is_empty() { String::new() } else { format!("{cut_text}…") });
            if let Some(object) = shown.as_object_mut() {
                object.insert(field.to_string(), json!(value.clone().unwrap_or_default()));
            }
        }
    }
    if size(&shown) <= room { Some(shown) } else { None }
}

/// `summarizeUploadPaths(paths)`: at most three quoted paths, each capped at
/// 200 characters, then a count of the rest.
pub fn summarize_upload_paths(paths: &[String]) -> String {
    let shown = paths
        .iter()
        .take(3)
        .map(|path| {
            let shortened = if js_length(path) > 200 { format!("{}…", js_slice(path, 0, 199)) } else { path.clone() };
            serde_json::to_string(&shortened).unwrap_or_else(|_| "\"\"".to_string())
        })
        .collect::<Vec<_>>()
        .join(", ");
    if paths.len() > 3 {
        format!("{} files ({}, and {} more)", paths.len(), shown, paths.len() - 3)
    } else {
        shown
    }
}

// ---------------------------------------------------------------------------
// Subagent runs and request context
// ---------------------------------------------------------------------------

/// `DesktopBrowserSubagentRun`: a `BrowserController` plus liveness.
pub trait DesktopBrowserSubagentRun: std::fmt::Debug {
    fn run(&self) -> &BrowserSubagentRun;
    fn profile(&self) -> Option<&str>;
    fn description(&self) -> Option<&str>;
    /// `assertActive()`.
    fn assert_active(&self) -> Result<(), BrowserControlError>;
    fn to_controller(&self) -> BrowserController {
        BrowserController { run: self.run().clone(), profile: self.profile().map(str::to_string), description: self.description().map(str::to_string) }
    }
}

/// `RequestContext` of the `AsyncLocalStorage`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RequestContext {
    pub sessionId: Option<String>,
    pub run: Option<BrowserController>,
    pub revision: Option<u64>,
    pub workspaceRoot: Option<Option<String>>,
    pub permissionMode: Option<BrowserUploadPermissionMode>,
    pub imageMaxEdgePx: Option<f64>,
}

impl RequestContext {
    pub fn for_run(session_id: Option<String>, run: Option<BrowserController>, image_max_edge_px: Option<f64>) -> Self {
        Self { sessionId: session_id, run, revision: None, workspaceRoot: None, permissionMode: None, imageMaxEdgePx: image_max_edge_px }
    }

    /// `runBrowserAutomation` stores only these three fields.
    pub fn stored(&self) -> Self {
        Self { sessionId: self.sessionId.clone(), run: self.run.clone(), imageMaxEdgePx: self.imageMaxEdgePx, ..Self::default() }
    }
}

/// One `kimi.browser/1.0.0` request; the union members share this shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserRunRequest {
    pub protocol: String,
    pub operation: String,
    pub input: serde_json::Map<String, Value>,
}

impl BrowserRunRequest {
    pub fn from_value(value: &Value) -> Self {
        let object = value.as_object().cloned().unwrap_or_default();
        Self {
            protocol: object.get("protocol").and_then(Value::as_str).unwrap_or("").to_string(),
            operation: object.get("operation").and_then(Value::as_str).unwrap_or("").to_string(),
            input: object,
        }
    }

    /// The whole request as the page helpers receive it.
    pub fn to_value(&self) -> Value {
        Value::Object(self.input.clone())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.input.get(key)
    }

    pub fn text(&self, key: &str) -> String {
        self.get(key).and_then(Value::as_str).unwrap_or("").to_string()
    }

    pub fn boolean(&self, key: &str) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Value::as_f64)
    }
}
// ---------------------------------------------------------------------------
// Injectable surfaces
// ---------------------------------------------------------------------------

/// The `MainWindow` as far as the automation touches it.
pub trait BrowserAutomationWindow {
    fn web_contents_id(&self) -> i64;
    fn is_destroyed(&self) -> bool;
    fn send(&mut self, channel: &str, payload: &Value);
}

/// `BrowserActivityHandle`.
pub trait BrowserActivityHandle {
    fn target(&mut self, pending: PendingActivityTarget);
    fn end(&mut self);
}

/// `Promise<BrowserActivityTarget | null>`.
pub enum PendingActivityTarget {
    Ready(Option<Value>),
    Pending(Box<dyn FnOnce() -> Option<Value>>),
}

impl PendingActivityTarget {
    pub fn resolve(self) -> Option<Value> {
        match self {
            Self::Ready(target) => target,
            Self::Pending(resolve) => resolve(),
        }
    }
}

/// Placeholder handle for hosts that do not track activity.
pub struct NoopActivityHandle;

impl BrowserActivityHandle for NoopActivityHandle {
    fn target(&mut self, pending: PendingActivityTarget) {
        let _ = pending;
    }
    fn end(&mut self) {}
}

/// Resolves a stored run back to the live object (`resolve(sessionId, run)`).
pub trait BrowserSubagentRunLookup {
    fn lookup(&mut self, run: &BrowserSubagentRun) -> Option<Rc<dyn DesktopBrowserSubagentRun>>;
}

/// `validateControl(tab, signal, require)`: the check repeated right before
/// the page action.
pub trait BrowserValidateControl {
    fn validate(&mut self, host: &mut dyn BrowserAutomationHost) -> Result<(), BrowserAutomationFailure>;
}

/// Which `require*Tab` a control validator repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequireTab {
    Controlled,
    ActivePage,
    Page,
}

/// `validateControl` for one tab: re-requires it and fails when the tab or its
/// lease changed.
pub struct ControlValidator<'a> {
    tab: BrowserTabSnapshot,
    lease: Option<String>,
    require: RequireTab,
    signal: Option<&'a dyn AutomationAbortSignal>,
    leases: &'a mut BTreeMap<String, String>,
}

impl<'a> ControlValidator<'a> {
    pub fn new(
        tab: &BrowserTabSnapshot,
        lease: Option<String>,
        require: RequireTab,
        signal: Option<&'a dyn AutomationAbortSignal>,
        leases: &'a mut BTreeMap<String, String>,
    ) -> Self {
        Self { tab: tab.clone(), lease, require, signal, leases }
    }
}

impl BrowserValidateControl for ControlValidator<'_> {
    fn validate(&mut self, host: &mut dyn BrowserAutomationHost) -> Result<(), BrowserAutomationFailure> {
        let current = match self.require {
            RequireTab::Controlled => require_controlled_tab_with(host, self.leases, self.signal, &self.tab.tabId, false)?,
            RequireTab::ActivePage => require_active_page_tab_with(host, self.leases, self.signal, &self.tab.tabId)?,
            RequireTab::Page => require_page_tab_with(host, self.leases, self.signal, &self.tab.tabId)?,
        };
        let current_lease = self.leases.get(&current.tabId).cloned();
        validate_control(&self.tab, self.lease.as_deref(), &current, current_lease.as_deref())
            .map_err(BrowserAutomationFailure::from)
    }
}

/// `validateControl(tab, signal, require)`: the tab and its lease must be the
/// ones the operation started under.
pub fn validate_control(
    tab: &BrowserTabSnapshot,
    lease: Option<&str>,
    current: &BrowserTabSnapshot,
    current_lease: Option<&str>,
) -> Result<(), BrowserAutomationError> {
    if current.browserId != tab.browserId || current_lease != lease {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::TabNotActive,
            "Browser control changed; request a new operation under the current control.",
        ));
    }
    Ok(())
}

/// The browser view/page/dialog surfaces, the renderer channel, the session
/// context store and the module-level environment.
pub trait BrowserAutomationHost {
    // -- window and renderer channel -----------------------------------------
    /// `hostWindow` as a live window, `None` once destroyed or detached.
    fn live_window_id(&mut self) -> Option<i64> {
        None
    }
    fn has_host_window(&mut self) -> bool {
        self.live_window_id().is_some()
    }
    fn set_host_window(&mut self, window: Box<dyn BrowserAutomationWindow>) {}
    fn clear_host_window(&mut self) {}
    /// Registers the `closed` handler of `win`; it calls
    /// [`on_browser_automation_window_closed`].
    fn register_window_closed(&mut self, window_id: i64) {}
    fn send_to_window(&mut self, channel: &str, payload: &Value) {
        let _ = (channel, payload);
    }
    fn reject_pending_ui_requests(&mut self, message: &str) {
        let _ = message;
    }
    fn next_ui_request_id(&mut self) -> u64 {
        0
    }
    /// Adds one pending request so its response can be settled.
    fn remember_ui_request(&mut self, request_id: u64) {
        let _ = request_id;
    }
    fn send_ui_request(&mut self, message: &BrowserUiRequestMessage) {
        let _ = message;
    }
    /// Waits for the answer, the `UI_REQUEST_TIMEOUT_MS` timer or the abort.
    fn await_ui_response(&mut self, request_id: u64, signal: Option<&dyn AutomationAbortSignal>) -> UiRequestOutcome {
        let _ = (request_id, signal);
        UiRequestOutcome::TimedOut
    }
    /// Hands an answer to the pending request; false once it settled.
    fn settle_ui_response(&mut self, request_id: u64, response: BrowserUiResponse) -> bool {
        let _ = (request_id, response);
        false
    }
    fn clear_ui_request(&mut self, request_id: u64) {
        let _ = request_id;
    }
    /// `withBrowserReceipt(sessionId, work)`.
    fn run_with_receipt(
        &mut self,
        session_id: Option<&str>,
        work: &mut dyn FnMut(&mut dyn BrowserAutomationHost) -> BrowserRunResult,
    ) -> (BrowserRunResult, Option<String>)
    where
        Self: Sized,
    {
        let _ = session_id;
        let this: &mut dyn BrowserAutomationHost = self;
        (work(this), None)
    }

    // -- browser view ---------------------------------------------------------
    fn list_browser_states(&mut self) -> Vec<BrowserStateEntry> {
        Vec::new()
    }
    fn get_browser_state(&mut self, browser_id: &str) -> BrowserTabSnapshot {
        let _ = browser_id;
        BrowserTabSnapshot::default()
    }
    fn get_browser_page(&mut self, browser_id: &str) -> Option<BrowserPageInfo> {
        let _ = browser_id;
        None
    }
    fn browser_downloads_directory(&mut self) -> String {
        String::new()
    }
    fn browser_history_target_is_local_file(&mut self, browser_id: &str, delta: i32) -> bool {
        let _ = (browser_id, delta);
        false
    }
    fn browser_local_pages_allowed(&mut self) -> bool {
        false
    }
    fn run_browser_history_navigation(&mut self, browser_id: &str, action: HistoryAction) -> HistoryNavigationOutcome {
        let _ = (browser_id, action);
        HistoryNavigationOutcome::default()
    }
    fn navigate_browser(&mut self, browser_id: &str, address: &str, options: NavigateOptions<'_>) -> NavigateOutcome {
        let _ = (browser_id, address, options);
        NavigateOutcome::default()
    }
    fn update_browser_device_mode(
        &mut self,
        browser_id: &str,
        device: &Value,
        validate: &mut dyn BrowserValidateControl,
    ) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
        let _ = (browser_id, device, validate);
        Ok(BrowserTabSnapshot::default())
    }
    fn restore_browser(&mut self, browser_id: &str) {
        let _ = browser_id;
    }
    fn browser_stop_loading(&mut self, browser_id: &str) {
        let _ = browser_id;
    }
    fn wait_for_browser_load(&mut self, browser_id: &str, state: &str, timeout_ms: f64) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, state, timeout_ms);
        Ok(())
    }
    fn wait_for_browser_condition(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn BrowserValidateControl,
    ) -> Result<BrowserWaitResult, BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("browser condition wait is unavailable".to_string()))
    }

    // -- browser page ---------------------------------------------------------
    fn crop_browser_screenshot(&mut self, browser_id: &str, request: &Value, image_max_edge_px: f64) -> Result<Value, BrowserAutomationFailure> {
        let _ = (browser_id, request, image_max_edge_px);
        Err(BrowserAutomationFailure::Other("crop is unavailable".to_string()))
    }
    fn capture_browser_visual(&mut self, browser_id: &str, image_max_edge_px: f64) -> Result<Value, BrowserAutomationFailure> {
        let _ = (browser_id, image_max_edge_px);
        Err(BrowserAutomationFailure::Other("capture is unavailable".to_string()))
    }
    fn click_browser_visual_if_interactive(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn BrowserValidateControl,
    ) -> Result<Value, BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("click is unavailable".to_string()))
    }
    fn click_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("click is unavailable".to_string()))
    }
    fn hover_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("hover is unavailable".to_string()))
    }
    fn scroll_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("scroll is unavailable".to_string()))
    }
    fn drag_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("drag is unavailable".to_string()))
    }
    fn drag_path_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("drag path is unavailable".to_string()))
    }
    fn type_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("type is unavailable".to_string()))
    }
    fn press_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn BrowserValidateControl) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate);
        Err(BrowserAutomationFailure::Other("press is unavailable".to_string()))
    }
    fn run_browser_element_action(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn BrowserValidateControl,
        activity: Option<&mut dyn BrowserActivityHandle>,
    ) -> Result<(), BrowserAutomationFailure> {
        let _ = (browser_id, request, validate, activity);
        Err(BrowserAutomationFailure::Other("element action is unavailable".to_string()))
    }
    fn read_browser_text(&mut self, browser_id: &str, request: &Value) -> Result<Value, BrowserAutomationFailure> {
        let _ = (browser_id, request);
        Err(BrowserAutomationFailure::Other("text read is unavailable".to_string()))
    }
    fn read_browser_elements(&mut self, browser_id: &str, request: &Value) -> Result<Value, BrowserAutomationFailure> {
        let _ = (browser_id, request);
        Err(BrowserAutomationFailure::Other("elements read is unavailable".to_string()))
    }
    fn browser_page_dialog_control_ready(&mut self, browser_id: &str) -> Result<(), String> {
        let _ = browser_id;
        Ok(())
    }

    // -- dialogs ---------------------------------------------------------------
    fn blocking_browser_dialogs(&mut self, browser_id: &str) -> Vec<BrowserPageDialog> {
        let _ = browser_id;
        Vec::new()
    }
    fn get_browser_dialog(&mut self, dialog_id: &str) -> Option<BrowserPageDialog> {
        let _ = dialog_id;
        None
    }
    fn answering_browser_dialog(&mut self, browser_id: &str) -> Option<AnsweringBrowserDialog> {
        let _ = browser_id;
        None
    }
    fn has_blocking_browser_dialog(&mut self, browser_id: &str) -> bool {
        let _ = browser_id;
        false
    }
    fn has_pending_child_upload_dialog(&mut self, parent_dialog_id: &str) -> bool {
        let _ = parent_dialog_id;
        false
    }
    fn on_browser_dialog_opened(&mut self, browser_id: &str, listener: Box<dyn BrowserDialogOpenListener>) -> Box<dyn FnOnce()> {
        let _ = (browser_id, listener);
        Box::new(|| {})
    }
    fn open_browser_dialog(&mut self, input: BrowserDialogUploadInput) -> Option<String> {
        let _ = input;
        None
    }
    fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome {
        let _ = (dialog_id, response, by);
        DialogRespondOutcome::NotFound
    }
    fn has_pending_browser_events(&mut self) -> bool {
        false
    }
    fn list_pending_browser_dialogs(&mut self, tabs: &BTreeMap<String, String>) -> Vec<Value> {
        let _ = tabs;
        Vec::new()
    }
    fn take_browser_notices(&mut self, browser_id: &str, fits: &mut dyn FnMut(&str) -> bool) -> Vec<String> {
        let _ = (browser_id, fits);
        Vec::new()
    }
    fn take_browser_dialog_records(&mut self, browser_id: &str, fits: &mut dyn FnMut(&Value) -> bool) -> Vec<Value> {
        let _ = (browser_id, fits);
        Vec::new()
    }
    fn has_queued_browser_events(&mut self, browser_id: &str) -> bool {
        let _ = browser_id;
        false
    }
    fn has_browser_dialog_reminder(&mut self) -> bool {
        false
    }
    fn take_browser_dialog_reminder(&mut self, tabs: &BTreeMap<String, String>, fits: &mut dyn ReminderFits) -> TakeBrowserDialogReminderResult {
        let _ = (tabs, fits);
        TakeBrowserDialogReminderResult::default()
    }
    fn forget_browser_dialog_session(&mut self, browser_ids: &[String]) {
        let _ = browser_ids;
    }

    // -- activity --------------------------------------------------------------
    fn begin_browser_activity(&mut self, browser_id: &str, kind: BrowserActivity) -> Box<dyn BrowserActivityHandle> {
        let _ = (browser_id, kind);
        Box::new(NoopActivityHandle)
    }
    fn notify_browser_agent_action(&mut self, browser_id: &str) {
        let _ = browser_id;
    }

    // -- session context store and environment ---------------------------------
    /// `requestSession.getStore()`.
    fn request_context(&mut self) -> Option<RequestContext>;
    /// Mutates the stored context in place.
    fn update_request_context(&mut self, update: &mut dyn FnMut(&mut RequestContext));
    /// Swaps the store (`requestSession.run`) and returns the previous one.
    fn replace_request_context(&mut self, context: Option<RequestContext>) -> Option<RequestContext>;
    fn now_ms(&mut self) -> f64;
    fn home_directory(&mut self) -> String;
    /// `getBrowserData()`.
    fn browser_data(&mut self) -> BrowserDataSnapshot;
    /// `getBrowserDownloads()`.
    fn browser_downloads(&mut self) -> Vec<BrowserDownloadEntry>;
    /// `process.platform`.
    fn platform(&mut self) -> &'static str;
}

#[derive(Default)]
pub struct DesktopBrowserAutomationHost {
    pub context: Option<RequestContext>,
}

impl BrowserAutomationHost for DesktopBrowserAutomationHost {
    fn request_context(&mut self) -> Option<RequestContext> {
        self.context.clone()
    }
    fn update_request_context(&mut self, update: &mut dyn FnMut(&mut RequestContext)) {
        if let Some(ctx) = self.context.as_mut() {
            update(ctx);
        }
    }
    fn replace_request_context(&mut self, context: Option<RequestContext>) -> Option<RequestContext> {
        std::mem::replace(&mut self.context, context)
    }
    fn now_ms(&mut self) -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }
    fn home_directory(&mut self) -> String {
        crate::apps::desktop::src::main::app::ui_state::default_ui_state_file()
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default()
    }
    fn browser_data(&mut self) -> BrowserDataSnapshot {
        BrowserDataSnapshot {
            history: Vec::new(),
            preferences: BrowserPreferences {
                agentControl: true,
                subagentControl: false,
                agentLocalFiles: false,
                searchEngine: "google".to_string(),
                autoplay: "allow".to_string(),
                sound: "on".to_string(),
                askWhereToSave: false,
                defaultZoomFactor: 1.0,
                customUserAgent: None,
                userAgentPresets: Vec::new(),
                agentDownloadDirectory: None,
                agentDownloadLimitBytes: None,
            },
            defaultUserAgent: String::new(),
            agentDownloads: None,
        }
    }
    fn browser_downloads(&mut self) -> Vec<BrowserDownloadEntry> {
        Vec::new()
    }
    fn platform(&mut self) -> &'static str {
        if cfg!(target_os = "macos") {
            "darwin"
        } else if cfg!(target_os = "windows") {
            "win32"
        } else {
            "linux"
        }
    }
}

/// `fileUploadNeedsApproval` context assembled by `respondPageDialog`.
pub fn upload_context(
    workspace_root: Option<&str>,
    downloads_directory: &str,
    home_directory: &str,
    permission_mode: Option<BrowserUploadPermissionMode>,
) -> BrowserUploadContext {
    BrowserUploadContext {
        workspace_root: workspace_root.map(str::to_string),
        downloads_directory: downloads_directory.to_string(),
        home_directory: home_directory.to_string(),
        permission_mode: permission_mode,
    }
}

// ---------------------------------------------------------------------------
// Window attachment
// ---------------------------------------------------------------------------

/// `attachBrowserAutomationWindow(win)`: replacing the renderer rejects every
/// pending request; closing the current window does the same.
pub fn attach_browser_automation_window(host: &mut dyn BrowserAutomationHost, window: Box<dyn BrowserAutomationWindow>) {
    let window_id = window.web_contents_id();
    // TS compares window identity (`hostWindow !== win`), not contents ids.
    let replaced = host.has_host_window();
    if replaced {
        host.reject_pending_ui_requests("Browser renderer was replaced.");
    }
    host.set_host_window(window);
    host.register_window_closed(window_id);
}

/// The `closed` handler: only the window that is still current clears it.
pub fn on_browser_automation_window_closed(host: &mut dyn BrowserAutomationHost, window_id: i64) {
    if host.live_window_id() != Some(window_id) {
        return;
    }
    host.clear_host_window();
    host.reject_pending_ui_requests("Browser renderer is unavailable.");
}

/// `isBrowserAutomationRenderer(sender)`.
pub fn is_browser_automation_renderer(host: &mut dyn BrowserAutomationHost, sender: &BrowserRendererContents) -> bool {
    host.live_window_id() == Some(sender.id)
}

/// `handleBrowserUiResponse(sender, value)`: route one renderer answer to its
/// pending request.
pub fn handle_browser_ui_response(host: &mut dyn BrowserAutomationHost, sender: &BrowserRendererContents, value: &Value) {
    if !is_browser_automation_renderer(host, sender) {
        return;
    }
    let Some(response) = as_browser_ui_response(value) else { return };
    host.settle_ui_response(response.request_id, response);
}

// ---------------------------------------------------------------------------
// requestBrowserUi
// ---------------------------------------------------------------------------

/// `requestBrowserUi(command, signal, refreshing)`: send one command to the
/// renderer and resolve with its state after the ownership checks.
pub fn request_browser_ui(
    host: &mut dyn BrowserAutomationHost,
    runs: &mut dyn BrowserSubagentRunLookup,
    command: BrowserUiCommand,
    signal: Option<&dyn AutomationAbortSignal>,
    refreshing: bool,
) -> Result<BrowserUiState, BrowserAutomationFailure> {
    let context = host.request_context().unwrap_or_default();
    if let Some(controller) = &context.run {
        match runs.lookup(&controller.run) {
            Some(run) => run.assert_active()?,
            None => return Err(subagent_unavailable()),
        }
    }
    if host.live_window_id().is_none() {
        return Err(BrowserAutomationError::new(BrowserErrorCode::BrowserUnavailable, "Browser renderer is unavailable.").into());
    }
    if signal.map(|signal| signal.aborted()).unwrap_or(false) {
        return Err(BrowserAutomationError::new(BrowserErrorCode::OperationAborted, "Browser operation was aborted.").into());
    }
    let request_id = host.next_ui_request_id();
    host.remember_ui_request(request_id);
    host.send_ui_request(&BrowserUiRequestMessage {
        request_id,
        directive: BrowserUiDirective::Command(command.clone()),
        session_id: context.sessionId.clone(),
        controller: context.run.clone(),
    });
    let response = match host.await_ui_response(request_id, signal) {
        UiRequestOutcome::Responded(response) => response,
        UiRequestOutcome::TimedOut => {
            host.clear_ui_request(request_id);
            host.send_to_window(BROWSERAUTOMATIONUIREQUEST, &json!({ "requestId": request_id, "cancel": true }));
            return Err(BrowserAutomationError::retryable(BrowserErrorCode::BrowserUnavailable, "Browser renderer did not answer in time.").into());
        }
        UiRequestOutcome::Aborted => {
            host.clear_ui_request(request_id);
            host.send_to_window(BROWSERAUTOMATIONUIREQUEST, &json!({ "requestId": request_id, "cancel": true }));
            return Err(BrowserAutomationError::new(BrowserErrorCode::OperationAborted, "Browser operation was aborted.").into());
        }
    };
    if let Some(controller) = &context.run {
        match runs.lookup(&controller.run) {
            Some(run) => run.assert_active()?,
            None => return Err(subagent_unavailable()),
        }
    }
    if let Some(session_id) = &context.sessionId {
        let ownership = browser_control_ownership();
        if let Some(state) = &response.state {
            if context.run.is_none() {
                ownership.observe_turn(session_id, state.turn_id.as_deref());
            }
        }
        if !refreshing {
            let allow_release = context.run.is_some()
                && matches!(&command, BrowserUiCommand::ReleaseTab { .. } | BrowserUiCommand::CloseTab { .. });
            ownership.assert_allowed(Some(session_id), context.revision, context.run.as_ref().map(|controller| &controller.run), allow_release)?;
        }
    }
    match (response.ok, response.state) {
        (true, Some(state)) => Ok(state),
        _ => {
            let code = match &command {
                BrowserUiCommand::ReleaseTab { .. } | BrowserUiCommand::CloseTab { .. } => BrowserErrorCode::TabNotActive,
                _ => BrowserErrorCode::BrowserUnavailable,
            };
            Err(BrowserAutomationError::new(code, response.error.unwrap_or_else(|| "Browser renderer rejected the operation.".to_string())).into())
        }
    }
}

fn subagent_unavailable() -> BrowserAutomationFailure {
    BrowserAutomationFailure::Control(BrowserControlError::new(
        BrowserControlErrorCode::BrowserSubagentUnavailable,
        "This browser subagent run is no longer available.",
    ))
}

/// `browserSnapshot(signal)`.
pub fn browser_snapshot(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
) -> Result<BrowserSnapshot, BrowserAutomationFailure> {
    let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::GetState, signal, false)?;
    Ok(join_browser_snapshot(host, leases, true, None, &ui))
}

/// Lookup that resolves nothing; used where the TS has no live run object.
pub struct NoRuns;

impl BrowserSubagentRunLookup for NoRuns {
    fn lookup(&mut self, run: &BrowserSubagentRun) -> Option<Rc<dyn DesktopBrowserSubagentRun>> {
        let _ = run;
        None
    }
}

/// `joinBrowserSnapshot(ui)`: hide control from tabs the current run does not
/// own and attach the lease id to the controlled tab.
pub fn join_browser_snapshot(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    available: bool,
    requested: Option<&BrowserController>,
    ui: &BrowserUiState,
) -> BrowserSnapshot {
    let states: BTreeMap<String, BrowserStateEntry> = host
        .list_browser_states()
        .into_iter()
        .map(|entry| (entry.browserId.clone(), entry))
        .collect();
    let controller = ui.controlled_controller.as_ref();
    let owns_control = match requested {
        None => controller.is_none(),
        Some(requested) => controller.map(|controller| same_browser_subagent_run(&requested.run, &controller.run)).unwrap_or(false),
    };
    let controlled_tab_id = if owns_control { ui.controlled_tab_id.clone() } else { None };
    let mut tabs = Vec::with_capacity(ui.tabs.len());
    for tab in &ui.tabs {
        let native = states.get(&tab.browser_id);
        let mut state = match native {
            Some(entry) => entry.state.clone(),
            None => host.get_browser_state(&tab.browser_id),
        };
        // `const { favicon, renderable, ...state } = native?.state ?? getBrowserState(...)`
        state.favicon = None;
        state.renderable = None;
        state.tabId = tab.tab_id.clone();
        state.browserId = tab.browser_id.clone();
        state.active = controlled_tab_id.as_deref() == Some(tab.tab_id.as_str());
        state.visible = ui.panel_visible && ui.active_tab_id.as_deref() == Some(tab.tab_id.as_str());
        state.generation = native.map(|entry| entry.generation).unwrap_or(0.0);
        if state.active {
            if let Some(lease_id) = &ui.controlled_lease_id {
                leases.insert(tab.tab_id.clone(), lease_id.clone());
            }
        }
        tabs.push(state);
    }
    BrowserSnapshot {
        available,
        panelVisible: ui.panel_visible,
        activeTabId: controlled_tab_id,
        visibleTabId: if ui.panel_visible { ui.active_tab_id.clone() } else { None },
        tabs,
    }
}

// ---------------------------------------------------------------------------
// Control and page requirements
// ---------------------------------------------------------------------------

/// `requireTab(tabId)` on a snapshot.
pub fn find_tab<'a>(snapshot: &'a BrowserSnapshot, tab_id: &str) -> Result<&'a BrowserTabSnapshot, BrowserAutomationError> {
    snapshot.tabs.iter().find(|candidate| candidate.tabId == tab_id).ok_or_else(|| {
        BrowserAutomationError::new(BrowserErrorCode::TabNotFound, format!("Browser tab \"{tab_id}\" does not exist."))
    })
}

/// `requireControlled`: the tab must be under the agent's control.
pub fn require_controlled(tab: &BrowserTabSnapshot, lease: Option<&str>) -> Result<(), BrowserAutomationError> {
    if !tab.active || lease.is_none() {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::TabNotActive,
            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
        ));
    }
    Ok(())
}

/// `requireLoadedPage`: the error message, or the no-page message.
pub fn require_loaded_page(tab: &BrowserTabSnapshot) -> Result<(), BrowserAutomationError> {
    if tab.url.is_empty() || tab.error.is_some() {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::PageNotReady,
            tab.error.clone().unwrap_or_else(|| "Browser tab has no loaded page.".to_string()),
        ));
    }
    Ok(())
}

/// `refuseBlockedPage(tab)` for the first blocking dialog.
pub fn refuse_blocked_page(blocking: &[BrowserPageDialog]) -> Option<BrowserAutomationError> {
    let blocking = blocking.first()?;
    Some(BrowserAutomationError::retryable(
        BrowserErrorCode::DialogOpen,
        format!(
            "The page is showing {} {} dialog (dialogId {}) and cannot run other operations until it is answered. Read it with page.dialog.get and answer it with page.dialog.respond.",
            if blocking.kind == "alert" { "an" } else { "a" },
            blocking.kind,
            blocking.dialog_id
        ),
    ))
}

/// `refuseWaitingPage(tab)` after the blocked-page check.
pub fn refuse_waiting_page(answering: Option<&AnsweringBrowserDialog>, permissions: &[BrowserSitePermission]) -> Option<BrowserAutomationError> {
    if let Some(answering) = answering {
        if answering.by == "user" {
            return Some(BrowserAutomationError::retryable(
                BrowserErrorCode::WaitingForUser,
                format!(
                    "The user is answering the {} dialog {} (choosing or approving files for the page). Other page operations wait until it finishes; ask the user, then retry.",
                    answering.kind, answering.dialogId
                ),
            ));
        }
        return Some(BrowserAutomationError::retryable(
            BrowserErrorCode::DialogOpen,
            format!("Files are still being attached for the {} dialog {}. Retry after it finishes.", answering.kind, answering.dialogId),
        ));
    }
    if !permissions.is_empty() {
        let mut unique: Vec<&str> = Vec::new();
        for permission in permissions {
            let name = permission.as_str();
            if !unique.contains(&name) {
                unique.push(name);
            }
        }
        return Some(BrowserAutomationError::retryable(
            BrowserErrorCode::WaitingForUser,
            format!(
                "The page is waiting for the user to answer a site permission prompt ({}). Only the user can answer it; ask the user, then retry.",
                unique.join(", ")
            ),
        ));
    }
    None
}

/// `getBrowserPermissionRequests().filter(...).flatMap(...)` for one browser.
pub fn permission_names(browser_id: &str, requests: &[BrowserPermissionRequest]) -> Vec<BrowserSitePermission> {
    requests
        .iter()
        .filter(|request| request.browser_id == browser_id)
        .flat_map(|request| request.permissions.iter().copied())
        .collect()
}

/// `isLocalFileTab(tab)`.
pub fn is_local_file_tab(tab: &BrowserTabSnapshot, agent_local_files: bool, page_local_file: bool) -> bool {
    if agent_local_files {
        return false;
    }
    super::browser_view::is_local_file_url(&tab.url) || page_local_file
}

pub fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// `refuseLocalFilePage(tab)`.
pub fn refuse_local_file_page(tab: &BrowserTabSnapshot, is_local: bool) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    if is_local {
        return Err(BrowserAutomationError::new(BrowserErrorCode::LocalFilePage, BROWSER_LOCAL_FILE_REFUSAL));
    }
    Ok(tab.clone())
}

/// `redactLocalFileTab(tab)`.
pub fn redact_local_file_tab(tab: &BrowserTabSnapshot, is_local: bool) -> BrowserTabSnapshot {
    if !is_local {
        return tab.clone();
    }
    let mut redacted = tab.clone();
    redacted.url = String::new();
    redacted.urlTruncated = None;
    redacted.title = String::new();
    redacted.error = tab.error.as_ref().map(|_| "Navigation failed.".to_string());
    redacted
}

fn page_local_file(host: &mut dyn BrowserAutomationHost, browser_id: &str) -> bool {
    host.get_browser_page(browser_id).map(|page| page.localFile).unwrap_or(false)
}

fn agent_local_files(host: &mut dyn BrowserAutomationHost) -> bool {
    host.browser_data().preferences.agentLocalFiles
}

/// `requireControlledTab(tabId, signal, allowWaitingPage)`.
pub fn require_controlled_tab_with(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
    tab_id: &str,
    allow_waiting_page: bool,
) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
    let snapshot = browser_snapshot(host, leases, signal)?;
    let tab = find_tab(&snapshot, tab_id)?.clone();
    let local = is_local_file_tab(&tab, agent_local_files(host), page_local_file(host, &tab.browserId));
    let tab = refuse_local_file_page(&tab, local)?;
    if !allow_waiting_page {
        if let Some(error) = refuse_blocked_page(&host.blocking_browser_dialogs(&tab.browserId)) {
            return Err(error.into());
        }
        let permissions = permission_names(&tab.browserId, &get_browser_permission_requests());
        if let Some(error) = refuse_waiting_page(host.answering_browser_dialog(&tab.browserId).as_ref(), &permissions) {
            return Err(error.into());
        }
    }
    if is_browser_annotation_picking(&tab.browserId) {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "The user is selecting a browser annotation. Retry after selection finishes.").into());
    }
    require_controlled(&tab, leases.get(&tab.tabId).map(String::as_str))?;
    Ok(tab)
}

/// `requirePageTab(tabId, signal)`.
pub fn require_page_tab_with(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
    tab_id: &str,
) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
    let snapshot = browser_snapshot(host, leases, signal)?;
    let tab = find_tab(&snapshot, tab_id)?.clone();
    let local = is_local_file_tab(&tab, agent_local_files(host), page_local_file(host, &tab.browserId));
    Ok(refuse_local_file_page(&tab, local)?)
}

/// `requireReadablePageTab(tabId, signal)`.
pub fn require_readable_page_tab_with(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
    tab_id: &str,
) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
    let tab = require_page_tab_with(host, leases, signal, tab_id)?;
    if host.has_blocking_browser_dialog(&tab.browserId) {
        if let Some(error) = refuse_blocked_page(&host.blocking_browser_dialogs(&tab.browserId)) {
            return Err(error.into());
        }
    }
    if is_browser_annotation_picking(&tab.browserId) {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "The user is selecting a browser annotation. Retry after selection finishes.").into());
    }
    require_loaded_page(&tab)?;
    Ok(tab)
}

/// `requireActivePageTab(tabId, signal)`.
pub fn require_active_page_tab_with(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
    tab_id: &str,
) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
    let tab = require_controlled_tab_with(host, leases, signal, tab_id, false)?;
    require_loaded_page(&tab)?;
    if let Err(error) = host.browser_page_dialog_control_ready(&tab.browserId) {
        return Err(BrowserAutomationError::new(BrowserErrorCode::BrowserUnavailable, dialog_control_failure_message(&error)).into());
    }
    Ok(tab)
}

/// `requireActivePageTab`'s file-chooser failure message.
pub fn dialog_control_failure_message(error: &str) -> String {
    format!(
        "The browser could not take over the page's file chooser, so the input was not sent (a click could otherwise open a system file picker outside the browser tool). Retry the action; if it keeps failing, reload the tab. {error}"
    )
}

/// `isAgentLocalFileAddress(url)`: local files allowed and the address is one.
pub fn is_agent_local_file_address(host: &mut dyn BrowserAutomationHost, url: &str) -> bool {
    if !agent_local_files(host) {
        return false;
    }
    let platform = host.platform();
    crate::apps::desktop::src::shared::browser_local_file::local_file_address_url(url, platform).is_some()
}

/// `opensLocalFile(url, validate)`.
pub fn opens_local_file(
    host: &mut dyn BrowserAutomationHost,
    url: &str,
    validate: &mut dyn BrowserValidateControl,
) -> Result<bool, BrowserAutomationFailure> {
    if !is_agent_local_file_address(host, url) {
        return Ok(false);
    }
    if !host.browser_local_pages_allowed() {
        return Err(BrowserAutomationFailure::Other("browser-navigate: local pages need a build with file:// privileges turned off".to_string()));
    }
    validate.validate(host)?;
    Ok(true)
}

// ---------------------------------------------------------------------------
// Failure classification
// ---------------------------------------------------------------------------

/// `failure(operation, error)`: the typed code, else a message-based guess.
pub fn classify_failure(failure: &BrowserAutomationFailure) -> (BrowserErrorCode, String, Option<BrowserWaitEvidence>) {
    if let Some(code) = failure.code() {
        return (code, failure.message(), failure.last_observed());
    }
    let message = failure.message();
    let code = if contains_ascii_case_insensitive(&message, "timed out") {
        BrowserErrorCode::WaitTimeout
    } else if contains_ascii_case_insensitive(&message, "aborted") {
        BrowserErrorCode::OperationAborted
    } else if contains_ascii_case_insensitive(&message, "failed to load") || contains_ascii_case_insensitive(&message, "navigation") {
        BrowserErrorCode::NavigationFailed
    } else {
        BrowserErrorCode::InternalError
    };
    (code, message, None)
}

pub fn contains_ascii_case_insensitive(text: &str, needle: &str) -> bool {
    text.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
}

/// `failure(operation, error)` as a run result.
pub fn failure(operation: &str, failure: &BrowserAutomationFailure) -> BrowserRunResult {
    let (code, message, lastObserved) = classify_failure(failure);
    BrowserRunResult {
        ok: false,
        operation: operation.to_string(),
        fields: BrowserRunFields { error: Some(BrowserRunError { code, message, lastObserved }), ..BrowserRunFields::default() },
    }
}

/// `success(operation, fields)`: local file tabs are redacted from the result.
pub fn success(host: &mut dyn BrowserAutomationHost, operation: &str, fields: BrowserRunFields) -> BrowserRunResult {
    let local_files = agent_local_files(host);
    let mut fields = fields;
    if let Some(browser) = fields.browser.as_mut() {
        browser.tabs = browser
            .tabs
            .iter()
            .map(|tab| {
                let local = is_local_file_tab(tab, local_files, page_local_file(host, &tab.browserId));
                redact_local_file_tab(tab, local)
            })
            .collect();
    }
    if let Some(tab) = fields.tab.clone() {
        let local = is_local_file_tab(&tab, local_files, page_local_file(host, &tab.browserId));
        fields.tab = Some(redact_local_file_tab(&tab, local));
    }
    BrowserRunResult { ok: true, operation: operation.to_string(), fields }
}

// ---------------------------------------------------------------------------
// Search targets
// ---------------------------------------------------------------------------

/// `searchTarget(query)`: the engine's results URL, capped at the state URL
/// limit, plus the engine reported back to the model.
pub fn search_target(query: &str, engine: BrowserSearchEngine, url_max: usize) -> Result<NavigationTarget, BrowserAutomationError> {
    let url = browser_search_url(js_trim(query), engine);
    if js_length(&url) > url_max {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::InvalidRequest,
            format!("query is too long for a {} results URL; shorten it.", engine.def().name),
        ));
    }
    Ok(NavigationTarget { url, search: Some(engine) })
}

/// The configured search engine (`getBrowserData().preferences.searchEngine`).
pub fn configured_search_engine(preferences: &BrowserPreferences) -> BrowserSearchEngine {
    BrowserSearchEngine::parse(&preferences.searchEngine).unwrap_or(BrowserSearchEngine::Google)
}

/// `getBrowserData().history.filter(...).map(({ favicon, ...entry }) => entry)`.
pub fn history_entries(snapshot: &BrowserDataSnapshot, agent_local_files: bool) -> Vec<Value> {
    snapshot
        .history
        .iter()
        .filter(|entry| agent_local_files || !starts_with_ignore_case(&entry.url, "file:"))
        .map(|entry| {
            let mut value = history_to_value(entry);
            if let Some(object) = value.as_object_mut() {
                object.remove("favicon");
            }
            value
        })
        .collect()
}

/// `getBrowserDownloads()` serialized.
pub fn downloads_value(downloads: &[BrowserDownloadEntry]) -> Vec<Value> {
    downloads.iter().map(download_entry_to_value).collect()
}

// ---------------------------------------------------------------------------
// withBrowserEvents
// ---------------------------------------------------------------------------

/// The room left for events: the output budget minus the formatted result,
/// kept between [`EVENT_OUTPUT_MIN`] and [`EVENT_OUTPUT_MAX`].
pub fn event_room(result: &BrowserRunResult) -> isize {
    let limit = result
        .fields
        .text
        .as_ref()
        .and_then(|text| text.get("maxChars"))
        .or_else(|| result.fields.elements.as_ref().and_then(|elements| elements.get("maxChars")))
        .and_then(Value::as_f64);
    match limit {
        None => EVENT_OUTPUT_MAX as isize,
        Some(limit) => {
            let formatted = js_length(&format_browser_tool_result(&result.to_value()));
            (EVENT_OUTPUT_MAX as f64)
                .min((EVENT_OUTPUT_MIN as f64).max(limit - formatted as f64))
                .floor() as isize
        }
    }
}

/// The running output budget of `withBrowserEvents`.
struct EventBudget {
    room: isize,
}

impl EventBudget {
    /// `fits(item, force)` with `force` false: charge the item when it fits.
    fn fits(&mut self, item: &Value) -> bool {
        let size = json_size(item) as isize;
        if size > self.room {
            return false;
        }
        self.room -= size;
        true
    }
}

/// `withBrowserEvents(result, browserId)`: append pending dialogs, notices and
/// handled records while staying inside the output budget.
pub fn with_browser_events(host: &mut dyn BrowserAutomationHost, result: BrowserRunResult, browser_id: Option<&str>) -> BrowserRunResult {
    let listing = result.operation == "page.dialog.get";
    if !listing && !host.has_pending_browser_events() {
        return result;
    }
    let mut tabs: BTreeMap<String, String> = BTreeMap::new();
    // `try { const ui = await requestBrowserUi({ action: 'get_state' }, undefined, true); ... } catch {}`
    if let Ok(ui) = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::GetState, None, true) {
        for tab in &ui.tabs {
            tabs.insert(tab.browser_id.clone(), tab.tab_id.clone());
        }
    }
    if let Some(browser) = &result.fields.browser {
        for tab in &browser.tabs {
            tabs.insert(tab.browserId.clone(), tab.tabId.clone());
        }
    }
    if let Some(tab) = &result.fields.tab {
        tabs.insert(tab.browserId.clone(), tab.tabId.clone());
    }
    let mut browser_ids: Vec<String> = tabs.keys().cloned().collect();
    if let Some(browser_id) = browser_id {
        if !browser_ids.iter().any(|id| id == browser_id) {
            browser_ids.push(browser_id.to_string());
        }
    }
    let mut budget = EventBudget { room: event_room(&result) };
    let all_pending = host.list_pending_browser_dialogs(&tabs);
    let mut pending_dialogs: Vec<Value> = Vec::new();
    let reserved = budget.room.div_euclid(2);
    budget.room -= reserved;
    for dialog in &all_pending {
        let shown = if pending_dialogs.is_empty() { fit_pending_dialog(dialog, budget.room) } else { Some(dialog.clone()) };
        let Some(shown) = shown else { break };
        if !budget.fits(&shown) {
            break;
        }
        pending_dialogs.push(shown);
    }
    budget.room = budget.room.max(0) + reserved;
    let mut notices: Vec<String> = result.fields.notices.clone().unwrap_or_default();
    for id in &browser_ids {
        let taken_notices: Vec<String> = {
            let mut take_fits = |notice: &str| budget.fits(&json!(notice));
            host.take_browser_notices(id, &mut take_fits)
        };
        notices.extend(taken_notices);
    }
    let mut handled_dialogs: Vec<Value> = Vec::new();
    for id in &browser_ids {
        let taken_records: Vec<Value> = {
            let mut take_fits = |record: &Value| budget.fits(record);
            host.take_browser_dialog_records(id, &mut take_fits)
        };
        handled_dialogs.extend(taken_records);
    }
    handled_dialogs.sort_by(|a, b| settled_at(a).partial_cmp(&settled_at(b)).unwrap_or(std::cmp::Ordering::Equal));
    if pending_dialogs.len() < all_pending.len() {
        notices.push(format!(
            "{} more pending dialogs are not shown; answer the listed ones first or call page.dialog.get.",
            all_pending.len() - pending_dialogs.len()
        ));
    }
    if browser_ids.iter().any(|id| host.has_queued_browser_events(id)) {
        notices.push("More browser events are queued and will be reported with the next browser result.".to_string());
    }
    let mut fields = result.fields;
    if !pending_dialogs.is_empty() || listing {
        fields.pendingDialogs = Some(pending_dialogs);
    }
    if !handled_dialogs.is_empty() {
        fields.handledDialogs = Some(handled_dialogs);
    }
    if !notices.is_empty() {
        fields.notices = Some(notices);
    }
    BrowserRunResult { ok: result.ok, operation: result.operation, fields }
}

fn settled_at(value: &Value) -> f64 {
    value.get("settledAt").and_then(Value::as_f64).unwrap_or(0.0)
}

// ---------------------------------------------------------------------------
// runBrowserAutomation
// ---------------------------------------------------------------------------

/// `runBrowserAutomation(request, signal, sessionId, run, imageMaxEdgePx)`:
/// install the session context for the work, then restore the previous one.
pub fn run_browser_automation(
    host: &mut dyn BrowserAutomationHost,
    request: BrowserRunRequest,
    signal: Option<&dyn AutomationAbortSignal>,
    session_id: Option<String>,
    run: Option<BrowserController>,
    image_max_edge_px: Option<f64>,
) -> BrowserRunResult {
    let previous = host.replace_request_context(Some(RequestContext::for_run(session_id, run, image_max_edge_px)));
    let result = execute_browser_automation(host, &request, signal);
    host.replace_request_context(previous);
    result
}

/// `executeBrowserAutomation(request, signal)`: dispatch under a receipt scope
/// and merge the queued browser events into the result.
pub fn execute_browser_automation(host: &mut dyn BrowserAutomationHost, request: &BrowserRunRequest, signal: Option<&dyn AutomationAbortSignal>) -> BrowserRunResult {
    let stop = AutomationStop::new();
    let operation_signal = OperationAbortSignal { external: signal, stop: stop.clone() };
    let interrupt: InterruptSlot = Rc::new(RefCell::new(None));
    let mut off_dialog: Option<Box<dyn FnOnce()>> = None;
    let mut activity: Option<Box<dyn BrowserActivityHandle>> = None;
    let mut browser_id: Option<String> = None;
    let session_id = host.request_context().and_then(|context| context.sessionId);
    let (value, receipt_id) = run_with_receipt_default(host,
        session_id.as_deref(),
        &mut |host: &mut dyn BrowserAutomationHost| {
            let announce_browser_id = RefCell::new(None);
            let mut announce: Announce<'_> = &mut |host: &mut dyn BrowserAutomationHost, id: &str| {
                if announce_browser_id.borrow().is_none() {
                    *announce_browser_id.borrow_mut() = Some(id.to_string());
                }
                if off_dialog.is_none() && !request.operation.starts_with("page.dialog.") {
                    let slot = interrupt.clone();
                    let stop = stop.clone();
                    off_dialog = Some(host.on_browser_dialog_opened(
                        id,
                        Box::new(InterruptOnBlockingDialog { slot, stop }),
                    ));
                }
                if browser_operation_acts(&request.operation) {
                    host.notify_browser_agent_action(id);
                }
                if let Some(kind) = browser_activity_for(&request.operation) {
                    if activity.is_none() {
                        activity = Some(host.begin_browser_activity(id, kind));
                    }
                }
                activity.take()
            };
            let result = dispatch_browser_automation(host, request, Some(&operation_signal), &mut announce);
            browser_id = announce_browser_id.into_inner();
            result
        },
    );
    if let Some(dialog) = interrupt.borrow().clone() {
        let interrupted = interrupted_by_dialog(&request.operation, &dialog);
        let merged = with_browser_events(host, interrupted, browser_id.as_deref());
        if let Some(off) = off_dialog.take() {
            off();
        }
        if let Some(mut handle) = activity.take() {
            handle.end();
        }
        return merged;
    }
    let mut value = value;
    if let Some(receipt_id) = receipt_id {
        value.fields.receipt = Some(receipt_id);
    }
    let merged = with_browser_events(host, value, browser_id.as_deref());
    if let Some(off) = off_dialog.take() {
        off();
    }
    if let Some(mut handle) = activity.take() {
        handle.end();
    }
    merged
}

/// `interruptedByDialog(operation, dialog)`.
pub fn interrupted_by_dialog(operation: &str, dialog: &BrowserDialogOpened) -> BrowserRunResult {
    let article = if dialog.kind == "alert" { "an" } else { "a" };
    BrowserRunResult {
        ok: true,
        operation: operation.to_string(),
        fields: BrowserRunFields::notices(vec![format!(
            "The page opened {article} {} dialog (dialogId {}) during this operation and is waiting for an answer. Answer it with page.dialog.respond before other page operations. This operation may still be applied, fully or partly, once the dialog is answered; read the page state again before retrying it.",
            dialog.kind, dialog.dialogId
        )]),
    }
}

/// `page.dialog.respond` outcome recorded in the result.
pub fn dialog_outcome_value(dialog: &BrowserPageDialog, accept: bool) -> Value {
    json!({
        "dialogId": dialog.dialog_id,
        "kind": dialog.kind,
        "outcome": if accept || dialog.kind == "alert" { "accepted" } else { "dismissed" },
    })
}

// ---------------------------------------------------------------------------
// respondPageDialog
// ---------------------------------------------------------------------------

/// `respondPageDialog(request, tab, signal)` validation before the registry
/// call; `files` is checked only for an accepted file dialog.
pub fn validate_dialog_response(
    dialog: Option<&BrowserPageDialog>,
    tab_browser_id: &str,
    dialog_id: &str,
    text: Option<&str>,
    accept: bool,
    files: Option<&[String]>,
) -> Result<(), BrowserAutomationError> {
    let Some(dialog) = dialog else {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::DialogNotFound,
            format!("Dialog \"{dialog_id}\" is not pending in this tab. Call page.dialog.get for the current dialogs."),
        ));
    };
    if dialog.browser_id != tab_browser_id || dialog.kind == "download" {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::DialogNotFound,
            format!("Dialog \"{dialog_id}\" is not pending in this tab. Call page.dialog.get for the current dialogs."),
        ));
    }
    if dialog.kind == "upload" {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::WaitingForUser,
            "Only the user can approve an upload. It is shown to the user; ask them instead of retrying.",
        ));
    }
    if text.is_some() && dialog.kind != "prompt" {
        return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "text only applies to prompt dialogs."));
    }
    if dialog.kind == "file" && accept {
        let Some(files) = files else {
            return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "files is required to accept a file dialog."));
        };
        if dialog.multiple != Some(true) && files.len() > 1 {
            return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "This file input accepts one file; send a single path in files."));
        }
    }
    Ok(())
}

/// The `BrowserDialogResponse` sent after validation.
pub fn dialog_response(accept: bool, files: Option<Vec<String>>, text: Option<&str>) -> BrowserDialogResponse {
    BrowserDialogResponse {
        accept,
        files,
        text: if text.is_none() || !accept { None } else { text.map(str::to_string) },
    }
}

/// `respondBrowserDialog(...)` outcome mapping.
pub fn respond_outcome_error(outcome: DialogRespondOutcome, dialog_id: &str) -> Option<BrowserAutomationError> {
    match outcome {
        DialogRespondOutcome::Answered => None,
        DialogRespondOutcome::UserOnly => Some(BrowserAutomationError::new(
            BrowserErrorCode::WaitingForUser,
            "Only the user can answer this dialog. Ask the user instead of retrying.",
        )),
        DialogRespondOutcome::NotFound => Some(BrowserAutomationError::new(
            BrowserErrorCode::DialogNotFound,
            format!("Dialog \"{dialog_id}\" is no longer pending. Call page.dialog.get for the current dialogs."),
        )),
    }
}

/// The approval decision over the upload policy results.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadApproval {
    /// A path was rejected; the message starts with `Cannot upload: `.
    Invalid(String),
    Decided { paths: Vec<String>, needsApproval: bool },
}

pub fn upload_approval(decisions: &[BrowserUploadDecision]) -> UploadApproval {
    let mut paths = Vec::with_capacity(decisions.len());
    for decision in decisions {
        match decision {
            BrowserUploadDecision::Deny { reason } => return UploadApproval::Invalid(format!("Cannot upload: {reason}")),
            BrowserUploadDecision::Ok { path, .. } => paths.push(path.clone()),
        }
    }
    let needs_approval = decisions.iter().any(|decision| matches!(decision, BrowserUploadDecision::Ok { needs_approval: true, .. }));
    UploadApproval::Decided { paths, needsApproval: needs_approval }
}

/// `hasPendingChildUploadDialog` refusal when an approval already waits.
pub fn child_upload_waiting_error(paths: &[String], origin: &str) -> BrowserAutomationError {
    let site = if origin.is_empty() { "this page" } else { origin };
    BrowserAutomationError::new(
        BrowserErrorCode::WaitingForUser,
        format!(
            "An upload approval request for {} to {} is already waiting for the user. Ask the user to respond instead of retrying.",
            summarize_upload_paths(paths),
            site
        ),
    )
}

/// The message after the approval was opened.
pub fn upload_approval_requested_error(paths: &[String], origin: &str) -> BrowserAutomationError {
    let site = if origin.is_empty() { "this page" } else { origin };
    BrowserAutomationError::new(
        BrowserErrorCode::WaitingForUser,
        format!(
            "Uploading {} to {} needs the user's approval because the files are outside the workspace and Downloads. The request is shown to the user; the files are attached automatically if they allow it. Ask the user instead of retrying.",
            summarize_upload_paths(paths),
            site
        ),
    )
}

/// `{ accept, files?, text? }`: text is only sent for an accepted prompt.
pub fn respond_request(
    host: &mut dyn BrowserAutomationHost,
    tab: &BrowserTabSnapshot,
    request: &BrowserRunRequest,
    signal: Option<&dyn AutomationAbortSignal>,
    leases: &mut BTreeMap<String, String>,
) -> Result<BrowserPageDialog, BrowserAutomationFailure> {
    let dialog_id = request.text("dialogId");
    let dialog = host.get_browser_dialog(&dialog_id);
    let accept = request.boolean("accept");
    let file_paths: Option<Vec<String>> = request.get("files").and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect());
    validate_dialog_response(dialog.as_ref(), &tab.browserId, &dialog_id, request.get("text").and_then(Value::as_str), accept, file_paths.as_deref())?;
    let dialog = dialog.expect("validated dialog");
    let mut files: Option<Vec<String>> = None;
    if dialog.kind == "file" && accept {
        let paths = file_paths.unwrap_or_default();
        let context = host.request_context().unwrap_or_default();
        let downloads = host.browser_downloads_directory();
        let home = host.home_directory();
        let decisions: Vec<BrowserUploadDecision> = paths
            .iter()
            .map(|path| file_upload_needs_approval(path, &upload_context(context.workspaceRoot.as_ref().and_then(|root| root.as_deref()), &downloads, &home, context.permissionMode)))
            .collect();
        let (approved, needs_approval) = match upload_approval(&decisions) {
            UploadApproval::Invalid(message) => {
                return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, message).into())
            }
            UploadApproval::Decided { paths, needsApproval } => (paths, needsApproval),
        };
        let lease = leases.get(&tab.tabId).cloned();
        let mut validator = ControlValidator::new(tab, lease, RequireTab::Page, signal, leases);
        validator.validate(host)?;
        if needs_approval {
            if host.has_pending_child_upload_dialog(&dialog.dialog_id) {
                return Err(child_upload_waiting_error(&approved, &dialog.origin).into());
            }
            let input = BrowserDialogUploadInput {
                browserId: tab.browserId.clone(),
                kind: "upload".to_string(),
                origin: dialog.origin.clone(),
                files: approved.clone(),
                parentDialogId: dialog.dialog_id.clone(),
                userOnly: true,
                timeoutMs: UPLOAD_APPROVAL_TIMEOUT_MS,
                onAnswer: Box::new(AttachApprovedFiles { dialog_id: dialog.dialog_id.clone(), files: approved.clone() }),
            };
            if host.open_browser_dialog(input).is_none() {
                return Err(BrowserAutomationError::new(
                    BrowserErrorCode::DialogNotFound,
                    format!("Dialog \"{dialog_id}\" is no longer pending, so the upload was not requested. Call page.dialog.get for the current dialogs."),
                )
                .into());
            }
            return Err(upload_approval_requested_error(&approved, &dialog.origin).into());
        }
        files = Some(approved);
    }
    let outcome = host.respond_browser_dialog(&dialog.dialog_id, &dialog_response(accept, files, request.get("text").and_then(Value::as_str)), BrowserDialogAnswerer::Agent);
    if let Some(error) = respond_outcome_error(outcome, &dialog_id) {
        return Err(error.into());
    }
    Ok(dialog)
}

// ---------------------------------------------------------------------------
// dispatchBrowserAutomation
// ---------------------------------------------------------------------------

/// `announce(browserId)`: starts the activity of the operation, if it has
/// one, and returns its handle.
pub type Announce<'a> = &'a mut dyn FnMut(&mut dyn BrowserAutomationHost, &str) -> Option<Box<dyn BrowserActivityHandle>>;

/// Calls the receipt-scoped work callback on a trait object (keeps `Self` out
/// of the default method's signature requirement).
/// The default `run_with_receipt` behaviour for a trait-object host.
pub fn run_with_receipt_default(
    host: &mut dyn BrowserAutomationHost,
    session_id: Option<&str>,
    work: &mut dyn FnMut(&mut dyn BrowserAutomationHost) -> BrowserRunResult,
) -> (BrowserRunResult, Option<String>) {
    let _ = session_id;
    (work(host), None)
}

/// `dispatchBrowserAutomation(request, signal, announce)`: the protocol check,
/// the ownership revision refresh and the operation switch.
pub fn dispatch_browser_automation(
    host: &mut dyn BrowserAutomationHost,
    request: &BrowserRunRequest,
    signal: Option<&dyn AutomationAbortSignal>,
    announce: &mut Announce<'_>,
) -> BrowserRunResult {
    let operation = request.operation.clone();
    let mut leases: BTreeMap<String, String> = BTreeMap::new();
    let outcome = dispatch_operation(host, request, signal, announce, &mut leases);
    match outcome {
        Ok(result) => result,
        Err(rejected) => failure(&operation, &rejected),
    }
}

fn dispatch_operation(
    host: &mut dyn BrowserAutomationHost,
    request: &BrowserRunRequest,
    signal: Option<&dyn AutomationAbortSignal>,
    announce: &mut Announce<'_>,
    leases: &mut BTreeMap<String, String>,
) -> Result<BrowserRunResult, BrowserAutomationFailure> {
    let operation = request.operation.as_str();
    if request.protocol != BROWSER_AUTOMATION_PROTOCOL {
        return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "Unsupported Browser protocol version.").into());
    }
    let session_id = host.request_context().and_then(|context| context.sessionId);
    if let Some(session_id) = session_id {
        let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::GetState, signal, true)?;
        let workspace_root = ui.workspace_root.clone();
        let permission_mode = ui.permission_mode.as_deref().and_then(BrowserUploadPermissionMode::parse);
        let run = host.request_context().and_then(|context| context.run);
        let revision = browser_control_ownership().revision(Some(&session_id), run.as_ref().map(|controller| &controller.run));
        host.update_request_context(&mut |current| {
            current.workspaceRoot = workspace_root.clone();
            current.permissionMode = permission_mode;
            current.revision = Some(revision);
        });
        browser_control_ownership().assert_allowed(
            Some(&session_id),
            Some(revision),
            run.as_ref().map(|controller| &controller.run),
            false,
        )?;
    }
    let image_max_edge_px = host.request_context().and_then(|context| context.imageMaxEdgePx).unwrap_or(MAX_IMAGE_EDGE_PX);
    match operation {
        "browser.get_history" => {
            let agent_local_files = agent_local_files(host);
            let data = host.browser_data();
            let history = history_entries(&data, agent_local_files);
            Ok(success(host, operation, BrowserRunFields { history: Some(history), ..BrowserRunFields::default() }))
        }
        "browser.get_downloads" => {
            let downloads = host.browser_downloads();
            Ok(success(host, operation, BrowserRunFields { downloads: Some(downloads_value(&downloads)), ..BrowserRunFields::default() }))
        }
        "browser.get_device_profiles" => {
            let profiles: Vec<Value> = browser_device_profiles_value();
            Ok(success(host, operation, BrowserRunFields { deviceProfiles: Some(Value::Array(profiles)), ..BrowserRunFields::default() }))
        }
        "tab.set_device_mode" => {
            let tab_id = request.text("tabId");
            let tab = require_active_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            host.restore_browser(&tab.browserId);
            let device = request.get("device").cloned().unwrap_or(Value::Null);
            let updated = {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::ActivePage, signal, leases);
                host.update_browser_device_mode(&tab.browserId, &device, &mut validator)?
            };
            let _ = updated;
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "browser.get_state" => {
            let snapshot = browser_snapshot(host, leases, signal)?;
            Ok(success(host, operation, BrowserRunFields::browser(snapshot)))
        }
        "browser.activate_panel" => {
            let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::GetState, signal, false)?;
            let snapshot = join_browser_snapshot(host, leases, true, None, &ui);
            let shown = snapshot
                .tabs
                .iter()
                .find(|tab| ui.active_tab_id.as_deref() == Some(tab.tabId.as_str()))
                .or_else(|| snapshot.tabs.last())
                .cloned();
            if let Some(shown) = shown {
                let local = is_local_file_tab(&shown, agent_local_files(host), page_local_file(host, &shown.browserId));
                if local {
                    return Err(BrowserAutomationError::new(BrowserErrorCode::LocalFilePage, BROWSER_LOCAL_FILE_REFUSAL).into());
                }
            }
            let next = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::ActivatePanel, signal, false)?;
            {
                let snapshot = join_browser_snapshot(host, leases, true, None, &next);
                Ok(success(host, operation, BrowserRunFields::browser(snapshot)))
            }
        }
        "browser.create_tab" => {
            let engine = configured_search_engine(&host.browser_data().preferences);
            let target: Option<NavigationTarget> = match request.get("query") {
                Some(query) => Some(search_target(query.as_str().unwrap_or(""), engine, STATE_URL_MAX)?),
                None => match request.get("url") {
                    Some(url) => Some(NavigationTarget { url: url.as_str().unwrap_or("").to_string(), search: None }),
                    None => None,
                },
            };
            let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::CreateTab, signal, false)?;
            let Some(tab_id) = ui.controlled_tab_id.clone() else {
                return Err(BrowserAutomationError::new(BrowserErrorCode::InternalError, "Browser tab was not created.").into());
            };
            let mut tab = join_browser_snapshot(host, leases, true, None, &ui)
                .tabs
                .into_iter()
                .find(|candidate| candidate.tabId == tab_id)
                .ok_or_else(|| BrowserAutomationError::new(BrowserErrorCode::InternalError, "Created Browser tab is missing."))?;
            if let Some(target) = &target {
                announce(host, &tab.browserId);
                let navigate_error = {
                    let lease = leases.get(&tab.tabId).cloned();
                    let mut validator = ControlValidator::new(&tab, lease, RequireTab::Controlled, signal, leases);
                    let local_file = opens_local_file(host, &target.url, &mut validator)?;
                    let outcome = host.navigate_browser(
                        &tab.browserId,
                        &target.url,
                        NavigateOptions { validate: Some(&mut validator), local_file, on_cancelled: None },
                    );
                    outcome.state.error.clone()
                };
                if let Some(error) = navigate_error {
                    return Err(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, error).into());
                }
                tab = require_tab(host, leases, signal, &tab_id)?;
            }
            let browser = browser_snapshot(host, leases, signal)?;
            let mut notices = vec![
                "<system-reminder>You can later use browser.close_tab to close unused browser tabs that you created yourself. Do not close tabs created by the user or any other source.</system-reminder>".to_string(),
            ];
            if browser.tabs.len() > 5 {
                notices.push(format!("<system-reminder>There are {} open browser tabs. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>", browser.tabs.len()));
            }
            if browser.tabs.len() > 10 {
                notices.push(format!("<system-reminder>There are {} open browser tabs. Inform the user that more than ten tabs make the right sidebar crowded. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>", browser.tabs.len()));
            }
            Ok(success(host, operation, BrowserRunFields {
                tab: Some(tab),
                browser: Some(browser),
                notices: Some(notices),
                search: target.as_ref().and_then(|target| target.search_value()),
                ..BrowserRunFields::default()
            }))
        }
        "browser.release_tab" => {
            let tab_id = request.text("tabId");
            let tab = require_controlled_tab_with(host, leases, signal, &tab_id, true)?;
            let lease = leases.get(&tab.tabId).cloned().unwrap_or_default();
            let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::ReleaseTab { tab_id: tab_id.clone(), expected_lease_id: lease }, signal, false)?;
            {
                let snapshot = join_browser_snapshot(host, leases, true, None, &ui);
                Ok(success(host, operation, BrowserRunFields::browser(snapshot)))
            }
        }
        "browser.activate_tab" | "browser.switch_tab" => {
            let tab_id = request.text("tabId");
            require_page_tab_with(host, leases, signal, &tab_id)?;
            let command = if operation == "browser.switch_tab" { BrowserUiCommand::SwitchTab { tab_id: tab_id.clone() } } else { BrowserUiCommand::ActivateTab { tab_id: tab_id.clone() } };
            let ui = request_browser_ui(host, &mut NoRuns, command, signal, false)?;
            let browser = join_browser_snapshot(host, leases, true, None, &ui);
            let tab = find_tab(&browser, &tab_id)?.clone();
            Ok(success(host, operation, BrowserRunFields { browser: Some(browser), tab: Some(tab), ..BrowserRunFields::default() }))
        }
        "browser.close_tab" => {
            let tab_id = request.text("tabId");
            let tab = require_controlled_tab_with(host, leases, signal, &tab_id, true)?;
            announce(host, &tab.browserId);
            let lease = leases.get(&tab.tabId).cloned().unwrap_or_default();
            let ownership = browser_control_ownership();
            let release = ownership.expect_agent_close(&tab.browserId);
            let outcome = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::CloseTab { tab_id: tab_id.clone(), expected_lease_id: lease }, signal, false);
            release();
            let ui = outcome?;
            {
                let snapshot = join_browser_snapshot(host, leases, true, None, &ui);
                Ok(success(host, operation, BrowserRunFields::browser(snapshot)))
            }
        }
        "tab.get_state" => {
            let tab = require_tab(host, leases, signal, &request.text("tabId"))?;
            Ok(success(host, operation, BrowserRunFields::tab(tab)))
        }
        "tab.navigate" | "tab.search" => {
            let tab_id = request.text("tabId");
            let tab = require_controlled_tab_with(host, leases, signal, &tab_id, false)?;
            let target = if operation == "tab.search" {
                search_target(&request.text("query"), configured_search_engine(&host.browser_data().preferences), STATE_URL_MAX)?
            } else {
                NavigationTarget { url: request.text("url"), search: None }
            };
            announce(host, &tab.browserId);
            let mut cancelled = false;
            {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::Controlled, signal, leases);
                let local_file = opens_local_file(host, &target.url, &mut validator)?;
                let outcome = host.navigate_browser(
                    &tab.browserId,
                    &target.url,
                    NavigateOptions { validate: Some(&mut validator), local_file, on_cancelled: Some(&mut || cancelled = true) },
                );
                cancelled = cancelled || outcome.cancelled;
            }
            if cancelled {
                return Err(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, LEAVE_PENDING_MESSAGE).into());
            }
            let updated = require_tab(host, leases, signal, &tab_id)?;
            if let Some(error) = updated.error.clone() {
                return Err(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, error).into());
            }
            Ok(success(host, operation, BrowserRunFields { tab: Some(updated), search: target.search_value(), ..BrowserRunFields::default() }))
        }
        "tab.go_back" | "tab.go_forward" | "tab.reload" => {
            let tab_id = request.text("tabId");
            let tab = require_controlled_tab_with(host, leases, signal, &tab_id, false)?;
            announce(host, &tab.browserId);
            let action = match operation {
                "tab.go_back" => {
                    if !tab.canGoBack {
                        return Err(BrowserAutomationError::new(BrowserErrorCode::CannotGoBack, "Browser tab has no previous history entry.").into());
                    }
                    if !agent_local_files(host) && host.browser_history_target_is_local_file(&tab.browserId, -1) {
                        return Err(BrowserAutomationError::new(BrowserErrorCode::LocalFilePage, BROWSER_LOCAL_FILE_REFUSAL).into());
                    }
                    HistoryAction::Back
                }
                "tab.go_forward" => {
                    if !tab.canGoForward {
                        return Err(BrowserAutomationError::new(BrowserErrorCode::CannotGoForward, "Browser tab has no next history entry.").into());
                    }
                    if !agent_local_files(host) && host.browser_history_target_is_local_file(&tab.browserId, 1) {
                        return Err(BrowserAutomationError::new(BrowserErrorCode::LocalFilePage, BROWSER_LOCAL_FILE_REFUSAL).into());
                    }
                    HistoryAction::Forward
                }
                _ => {
                    if tab.url.is_empty() {
                        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "Browser tab has no page to reload.").into());
                    }
                    HistoryAction::Reload
                }
            };
            let outcome = host.run_browser_history_navigation(&tab.browserId, action);
            if let Some(error) = history_navigation_error(outcome) {
                return Err(error.into());
            }
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "tab.stop_loading" => {
            let tab_id = request.text("tabId");
            let tab = require_controlled_tab_with(host, leases, signal, &tab_id, false)?;
            announce(host, &tab.browserId);
            host.browser_stop_loading(&tab.browserId);
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "tab.wait_for_load" => {
            let tab_id = request.text("tabId");
            let tab = require_page_tab_with(host, leases, signal, &tab_id)?;
            if let Some(error) = refuse_blocked_page(&host.blocking_browser_dialogs(&tab.browserId)) {
                return Err(error.into());
            }
            announce(host, &tab.browserId);
            let state = request.text("state");
            let timeout = request.number("timeoutMs").unwrap_or(15_000.0);
            if let Err(error) = host.wait_for_browser_load(&tab.browserId, &state, timeout) {
                let message = error.message();
                return Err(wait_for_load_error(&message).into());
            }
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "page.visual.crop" => {
            let tab_id = request.text("tabId");
            let tab = require_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            let input = request.to_value();
            let crop = host.crop_browser_screenshot(&tab.browserId, &input, image_max_edge_px)?;
            Ok(success(host, operation, BrowserRunFields { crop: Some(crop), ..BrowserRunFields::default() }))
        }
        "page.visual.snapshot" => {
            let tab_id = request.text("tabId");
            let tab = require_readable_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            let visual = host.capture_browser_visual(&tab.browserId, image_max_edge_px)?;
            Ok(success(host, operation, BrowserRunFields { tab: Some(tab), visual: Some(visual), ..BrowserRunFields::default() }))
        }
        "page.visual.click_if_interactive" => {
            let tab_id = request.text("tabId");
            let tab = require_active_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            let input = request.to_value();
            let click = {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::ActivePage, signal, leases);
                host.click_browser_visual_if_interactive(&tab.browserId, &input, &mut validator)?
            };
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields { tab: Some(updated), click: Some(click), ..BrowserRunFields::default() }))
        }
        "page.visual.click" | "page.visual.hover" | "page.visual.scroll" | "page.visual.drag" | "page.visual.drag_path" | "page.visual.type_text" | "page.visual.press_key" => {
            let tab_id = request.text("tabId");
            let tab = require_active_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            let input = request.to_value();
            {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::ActivePage, signal, leases);
                match operation {
                    "page.visual.click" => host.click_browser_visual(&tab.browserId, &input, &mut validator)?,
                    "page.visual.hover" => host.hover_browser_visual(&tab.browserId, &input, &mut validator)?,
                    "page.visual.scroll" => host.scroll_browser_visual(&tab.browserId, &input, &mut validator)?,
                    "page.visual.drag" => host.drag_browser_visual(&tab.browserId, &input, &mut validator)?,
                    "page.visual.drag_path" => host.drag_path_browser_visual(&tab.browserId, &input, &mut validator)?,
                    "page.visual.type_text" => host.type_browser_visual(&tab.browserId, &input, &mut validator)?,
                    _ => host.press_browser_visual(&tab.browserId, &input, &mut validator)?,
                }
            }
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "page.wait_for" => {
            let tab_id = request.text("tabId");
            let tab = require_page_tab_with(host, leases, signal, &tab_id)?;
            if let Some(error) = refuse_blocked_page(&host.blocking_browser_dialogs(&tab.browserId)) {
                return Err(error.into());
            }
            announce(host, &tab.browserId);
            let input = request.to_value();
            let wait = {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::Page, signal, leases);
                host.wait_for_browser_condition(&tab.browserId, &input, &mut validator)?
            };
            Ok(success(host, operation, BrowserRunFields { wait: Some(wait), ..BrowserRunFields::default() }))
        }
        "page.text.snapshot" | "page.elements.snapshot" => {
            let tab_id = request.text("tabId");
            let tab = require_readable_page_tab_with(host, leases, signal, &tab_id)?;
            announce(host, &tab.browserId);
            let input = request.to_value();
            if operation == "page.text.snapshot" {
                let text = host.read_browser_text(&tab.browserId, &input)?;
                Ok(success(host, operation, BrowserRunFields { text: Some(text), ..BrowserRunFields::default() }))
            } else {
                let elements = host.read_browser_elements(&tab.browserId, &input)?;
                Ok(success(host, operation, BrowserRunFields { elements: Some(elements), ..BrowserRunFields::default() }))
            }
        }
        "page.element.click" | "page.element.hover" | "page.element.fill" | "page.element.type_text" | "page.element.press_key"
        | "page.element.select_option" | "page.element.set_checked" | "page.element.scroll_into_view" => {
            let tab_id = request.text("tabId");
            let tab = require_active_page_tab_with(host, leases, signal, &tab_id)?;
            let mut activity = announce(host, &tab.browserId);
            let input = request.to_value();
            {
                let lease = leases.get(&tab.tabId).cloned();
                let mut validator = ControlValidator::new(&tab, lease, RequireTab::ActivePage, signal, leases);
                let outcome = match activity.as_mut() {
                    Some(handle) => host.run_browser_element_action(&tab.browserId, &input, &mut validator, Some(handle.as_mut())),
                    None => host.run_browser_element_action(&tab.browserId, &input, &mut validator, None),
                };
                outcome?;
            }
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields::tab(updated)))
        }
        "page.dialog.get" => {
            let tab = require_page_tab_with(host, leases, signal, &request.text("tabId"))?;
            announce(host, &tab.browserId);
            Ok(success(host, operation, BrowserRunFields::tab(tab)))
        }
        "page.dialog.respond" => {
            let tab_id = request.text("tabId");
            let tab = require_page_tab_with(host, leases, signal, &tab_id)?;
            require_controlled(&tab, leases.get(&tab.tabId).map(String::as_str))?;
            announce(host, &tab.browserId);
            let dialog = respond_request(host, &tab, request, signal, leases)?;
            let accept = request.boolean("accept");
            let updated = require_tab(host, leases, signal, &tab_id)?;
            Ok(success(host, operation, BrowserRunFields {
                dialog: Some(dialog_outcome_value(&dialog, accept)),
                tab: Some(updated),
                ..BrowserRunFields::default()
            }))
        }
        _ => Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, format!("Unsupported Browser operation: {operation}.")).into()),
    }
}

/// `requireTab(tabId, signal)`: look the tab up in a fresh snapshot.
pub fn require_tab(
    host: &mut dyn BrowserAutomationHost,
    leases: &mut BTreeMap<String, String>,
    signal: Option<&dyn AutomationAbortSignal>,
    tab_id: &str,
) -> Result<BrowserTabSnapshot, BrowserAutomationFailure> {
    let snapshot = browser_snapshot(host, leases, signal)?;
    Ok(find_tab(&snapshot, tab_id)?.clone())
}

/// `tab.wait_for_load` error mapping: timeout / abort / navigation.
pub fn wait_for_load_error(message: &str) -> BrowserAutomationError {
    let code = if contains_ascii_case_insensitive(message, "timed out") {
        BrowserErrorCode::WaitTimeout
    } else if contains_ascii_case_insensitive(message, "aborted") {
        BrowserErrorCode::OperationAborted
    } else {
        BrowserErrorCode::NavigationFailed
    };
    BrowserAutomationError::new(code, message.to_string())
}

// ---------------------------------------------------------------------------
// Dialog reminder
// ---------------------------------------------------------------------------

fn tab_title_url(state: Option<&BrowserTabSnapshot>) -> (String, String) {
    let title = state.map(|state| state.title.as_str()).unwrap_or("");
    let url = state.map(|state| state.url.as_str()).unwrap_or("");
    (js_slice(title, 0, STATE_TITLE_MAX), js_slice(url, 0, STATE_URL_MAX))
}

/// One browser's tab list as `collectBrowserDialogReminder` sees it.
pub fn reminder_tabs(ui: &BrowserUiState) -> BTreeMap<String, String> {
    ui.tabs.iter().map(|tab| (tab.browser_id.clone(), tab.tab_id.clone())).collect()
}

/// The tab headers of a reminder: only tabs whose dialogs were shown, with the
/// title and URL sliced to 200/512.
pub fn reminder_tab_headers(
    tabs: &BTreeMap<String, String>,
    states: &BTreeMap<String, BrowserTabSnapshot>,
    pending: &[Value],
    handled: &[Value],
) -> Vec<crate::apps::desktop::src::backend::browser::host::BrowserDialogStopHeader> {
    let mut shown: Vec<String> = Vec::new();
    for item in pending.iter().chain(handled.iter()) {
        if let Some(tab_id) = item.get("tabId").and_then(Value::as_str) {
            if !shown.iter().any(|existing| existing == tab_id) {
                shown.push(tab_id.to_string());
            }
        }
    }
    tabs.iter()
        .filter(|(_, tab_id)| shown.contains(tab_id))
        .map(|(browser_id, tab_id)| {
            let (title, url) = tab_title_url(states.get(browser_id));
            crate::apps::desktop::src::backend::browser::host::BrowserDialogStopHeader { tab_id: tab_id.clone(), title, url }
        })
        .collect()
}

/// The `fits` pair of `collectBrowserDialogReminder`: the first pending dialog
/// is fitted, later ones are only measured; handled records share the rest.
pub struct ReminderBudget {
    used: isize,
    pending_room: isize,
    handled_room: Option<isize>,
}

impl Default for ReminderBudget {
    fn default() -> Self {
        Self { used: 0, pending_room: EVENT_OUTPUT_MAX as isize / 2, handled_room: None }
    }
}

impl ReminderFits for ReminderBudget {
    fn fits_pending(&mut self, dialog: &Value) -> Option<Value> {
        let shown = if self.used == 0 { fit_pending_dialog(dialog, self.pending_room) } else { Some(dialog.clone()) };
        let size = match &shown {
            None => return None,
            Some(shown) => json_size(shown) as isize,
        };
        if size > self.pending_room {
            return None;
        }
        self.pending_room -= size;
        self.used += size;
        shown
    }

    fn fits_handled(&mut self, record: &Value) -> bool {
        let room = *self.handled_room.get_or_insert(EVENT_OUTPUT_MAX as isize - self.used);
        let size = json_size(record) as isize;
        if size > room {
            return false;
        }
        self.handled_room = Some(room - size);
        true
    }
}

/// `collectBrowserDialogReminder(sessionId)` without the UI round trip: takes
/// one budgeted batch and returns the reminder, or `None` when nothing was
/// taken.
pub fn browser_dialog_reminder_from_taken(
    tabs: &BTreeMap<String, String>,
    states: &BTreeMap<String, BrowserTabSnapshot>,
    taken: TakeBrowserDialogReminderResult,
) -> Option<crate::apps::desktop::src::backend::browser::host::BrowserDialogReminder> {
    if taken.pendingDialogs.is_empty() && taken.handledDialogs.is_empty() {
        return None;
    }
    Some(crate::apps::desktop::src::backend::browser::host::BrowserDialogReminder {
        tabs: reminder_tab_headers(tabs, states, &taken.pendingDialogs, &taken.handledDialogs),
        pending_dialogs: taken.pendingDialogs,
        handled_dialogs: taken.handledDialogs,
        more: taken.more,
    })
}

/// The state map used for reminder tab headers.
pub fn browser_states_map(host: &mut dyn BrowserAutomationHost) -> BTreeMap<String, BrowserTabSnapshot> {
    host.list_browser_states().into_iter().map(|entry| (entry.browserId, entry.state)).collect()
}

/// `collectBrowserDialogReminder(sessionId)`: only when a reminder is pending,
/// and only if the UI state answered.
pub fn collect_browser_dialog_reminder(
    host: &mut dyn BrowserAutomationHost,
    session_id: &str,
) -> Option<crate::apps::desktop::src::backend::browser::host::BrowserDialogReminder> {
    if !host.has_browser_dialog_reminder() {
        return None;
    }
    // `await requestSession.run({ sessionId }, () => requestBrowserUi(...))`
    let previous = host.replace_request_context(Some(RequestContext { sessionId: Some(session_id.to_string()), ..RequestContext::default() }));
    let ui = request_browser_ui(host, &mut NoRuns, BrowserUiCommand::GetState, None, true);
    host.replace_request_context(previous);
    let ui = ui.ok()?;
    let tabs = reminder_tabs(&ui);
    if tabs.is_empty() {
        return None;
    }
    let mut budget = ReminderBudget::default();
    let taken = host.take_browser_dialog_reminder(&tabs, &mut budget);
    let states = browser_states_map(host);
    browser_dialog_reminder_from_taken(&tabs, &states, taken)
}

/// `forgetSessionBrowserDialogs(sessionId)`: forget the dialogs of every
/// browser controlled by the session.
pub fn forget_session_browser_dialogs(host: &mut dyn BrowserAutomationHost, session_id: &str) {
    let ownership = browser_control_ownership();
    let browser_ids: Vec<String> = host
        .list_browser_states()
        .into_iter()
        .map(|entry| entry.browserId)
        .filter(|browser_id| ownership.session_for(browser_id).as_deref() == Some(session_id))
        .collect();
    host.forget_browser_dialog_session(&browser_ids);
}

/// `BROWSER_DEVICE_PROFILES.map(...)`: mobile profiles keep their size in
//  portrait, desktop ones swap it into landscape.
pub fn browser_device_profiles_value() -> Vec<Value> {
    crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES
        .iter()
        .map(|profile| {
            json!({
                "profileId": profile.id,
                "width": if profile.mobile { profile.width } else { profile.height },
                "height": if profile.mobile { profile.height } else { profile.width },
                "deviceScaleFactor": profile.device_scale_factor,
                "mobile": profile.mobile,
                "touch": profile.touch,
                "orientation": if profile.mobile { "portrait" } else { "landscape" },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct TestWindow {
        id: i64,
    }

    impl BrowserAutomationWindow for TestWindow {
        fn web_contents_id(&self) -> i64 {
            self.id
        }
        fn is_destroyed(&self) -> bool {
            false
        }
        fn send(&mut self, _channel: &str, _payload: &Value) {}
    }

    struct TestHost {
        context: Option<RequestContext>,
        window: Option<Box<dyn BrowserAutomationWindow>>,
        rejected: Vec<String>,
        closed_registered: Vec<i64>,
        next_request_id: u64,
        ui_requests: Vec<BrowserUiRequestMessage>,
        responses: BTreeMap<u64, BrowserUiResponse>,
        pending_requests: std::collections::BTreeSet<u64>,
        receipt: Option<String>,
        await_outcome: Option<UiRequestOutcome>,
        states: Vec<BrowserStateEntry>,
        sent: Vec<Value>,
        dialogs: Vec<BrowserPageDialog>,
        answering: Option<AnsweringBrowserDialog>,
        data: BrowserDataSnapshot,
        downloads: Vec<BrowserDownloadEntry>,
        pending_events: bool,
        pending_dialogs: Vec<Value>,
        notices: Vec<String>,
        records: Vec<Value>,
        queued: bool,
        reminder: TakeBrowserDialogReminderResult,
        forgotten: Vec<String>,
        activities: Vec<String>,
        acted: Vec<String>,
        opened_listeners: usize,
        navigate_local: bool,
        history_outcome: HistoryNavigationOutcome,
        load_error: Option<String>,
        respond_outcome: DialogRespondOutcome,
    }

    impl Default for TestHost {
        fn default() -> Self {
            Self {
                context: None,
                window: None,
                rejected: Vec::new(),
                closed_registered: Vec::new(),
                next_request_id: 0,
                ui_requests: Vec::new(),
                responses: BTreeMap::new(),
                pending_requests: std::collections::BTreeSet::new(),
                receipt: None,
                await_outcome: None,
                states: Vec::new(),
                sent: Vec::new(),
                dialogs: Vec::new(),
                answering: None,
                data: BrowserDataSnapshot {
                    history: Vec::new(),
                    preferences: BrowserPreferences::defaults(),
                    defaultUserAgent: String::new(),
                    agentDownloads: None,
                },
                downloads: Vec::new(),
                pending_events: false,
                pending_dialogs: Vec::new(),
                notices: Vec::new(),
                records: Vec::new(),
                queued: false,
                reminder: TakeBrowserDialogReminderResult::default(),
                forgotten: Vec::new(),
                activities: Vec::new(),
                acted: Vec::new(),
                opened_listeners: 0,
                navigate_local: false,
                history_outcome: HistoryNavigationOutcome::default(),
                load_error: None,
                respond_outcome: DialogRespondOutcome::Answered,
            }
        }
    }

    impl BrowserAutomationHost for TestHost {
        fn live_window_id(&mut self) -> Option<i64> {
            self.window.as_ref().map(|window| window.web_contents_id())
        }
        fn has_host_window(&mut self) -> bool {
            self.window.is_some()
        }
        fn set_host_window(&mut self, window: Box<dyn BrowserAutomationWindow>) {
            self.window = Some(window);
        }
        fn clear_host_window(&mut self) {
            self.window = None;
        }
        fn register_window_closed(&mut self, window_id: i64) {
            self.closed_registered.push(window_id);
        }
        fn reject_pending_ui_requests(&mut self, message: &str) {
            self.rejected.push(message.to_string());
        }
        fn next_ui_request_id(&mut self) -> u64 {
            self.next_request_id += 1;
            self.next_request_id
        }
        fn send_ui_request(&mut self, message: &BrowserUiRequestMessage) {
            self.ui_requests.push(message.clone());
        }
        fn await_ui_response(&mut self, request_id: u64, _signal: Option<&dyn AutomationAbortSignal>) -> UiRequestOutcome {
            if let Some(outcome) = self.await_outcome.take() {
                return outcome;
            }
            match self.responses.remove(&request_id) {
                Some(response) => UiRequestOutcome::Responded(response),
                None => UiRequestOutcome::TimedOut,
            }
        }
        fn remember_ui_request(&mut self, request_id: u64) {
            self.pending_requests.insert(request_id);
        }
        fn settle_ui_response(&mut self, request_id: u64, response: BrowserUiResponse) -> bool {
            if !self.pending_requests.remove(&request_id) {
                return false;
            }
            self.responses.insert(request_id, response);
            true
        }
        fn clear_ui_request(&mut self, request_id: u64) {
            self.pending_requests.remove(&request_id);
            self.responses.remove(&request_id);
        }
        fn run_with_receipt(
            &mut self,
            _session_id: Option<&str>,
            work: &mut dyn FnMut(&mut dyn BrowserAutomationHost) -> BrowserRunResult,
        ) -> (BrowserRunResult, Option<String>) {
            (work(self), self.receipt.clone())
        }
        fn list_browser_states(&mut self) -> Vec<BrowserStateEntry> {
            self.states.clone()
        }
        fn get_browser_state(&mut self, _browser_id: &str) -> BrowserTabSnapshot {
            BrowserTabSnapshot { url: "https://fallback".into(), ..Default::default() }
        }
        fn browser_data(&mut self) -> BrowserDataSnapshot {
            self.data.clone()
        }
        fn browser_downloads(&mut self) -> Vec<BrowserDownloadEntry> {
            self.downloads.clone()
        }
        fn home_directory(&mut self) -> String {
            "/home/user".to_string()
        }
        fn platform(&mut self) -> &'static str {
            "linux"
        }
        fn request_context(&mut self) -> Option<RequestContext> {
            self.context.clone()
        }
        fn update_request_context(&mut self, update: &mut dyn FnMut(&mut RequestContext)) {
            let mut context = self.context.clone().unwrap_or_default();
            update(&mut context);
            self.context = Some(context);
        }
        fn replace_request_context(&mut self, context: Option<RequestContext>) -> Option<RequestContext> {
            std::mem::replace(&mut self.context, context)
        }
        fn now_ms(&mut self) -> f64 {
            1_000.0
        }
        fn blocking_browser_dialogs(&mut self, _browser_id: &str) -> Vec<BrowserPageDialog> {
            self.dialogs.clone()
        }
        fn answering_browser_dialog(&mut self, _browser_id: &str) -> Option<AnsweringBrowserDialog> {
            self.answering.clone()
        }
        fn get_browser_dialog(&mut self, dialog_id: &str) -> Option<BrowserPageDialog> {
            self.dialogs.iter().find(|dialog| dialog.dialog_id == dialog_id).cloned()
        }
        fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome {
            self.sent.push(json!({ "dialogId": dialog_id, "response": dialog_response_value(response), "by": by.as_str() }));
            self.respond_outcome
        }
        fn open_browser_dialog(&mut self, input: BrowserDialogUploadInput) -> Option<String> {
            self.sent.push(json!({ "opened": input.kind, "files": input.files, "parent": input.parentDialogId, "userOnly": input.userOnly, "timeoutMs": input.timeoutMs }));
            Some("approval-1".to_string())
        }
        fn has_pending_child_upload_dialog(&mut self, _parent_dialog_id: &str) -> bool {
            false
        }
        fn has_pending_browser_events(&mut self) -> bool {
            self.pending_events
        }
        fn list_pending_browser_dialogs(&mut self, _tabs: &BTreeMap<String, String>) -> Vec<Value> {
            self.pending_dialogs.clone()
        }
        fn take_browser_notices(&mut self, _browser_id: &str, fits: &mut dyn FnMut(&str) -> bool) -> Vec<String> {
            let mut taken = Vec::new();
            for notice in self.notices.clone() {
                if !fits(&notice) {
                    break;
                }
                taken.push(notice);
            }
            self.notices.retain(|notice| !taken.contains(notice));
            taken
        }
        fn take_browser_dialog_records(&mut self, _browser_id: &str, fits: &mut dyn FnMut(&Value) -> bool) -> Vec<Value> {
            let mut taken = Vec::new();
            for record in self.records.clone() {
                if !fits(&record) {
                    break;
                }
                taken.push(record);
            }
            self.records.retain(|record| !taken.contains(record));
            taken
        }
        fn has_queued_browser_events(&mut self, _browser_id: &str) -> bool {
            self.queued
        }
        fn has_browser_dialog_reminder(&mut self) -> bool {
            !self.reminder.pendingDialogs.is_empty() || !self.reminder.handledDialogs.is_empty()
        }
        fn take_browser_dialog_reminder(&mut self, _tabs: &BTreeMap<String, String>, fits: &mut dyn ReminderFits) -> TakeBrowserDialogReminderResult {
            let mut result = TakeBrowserDialogReminderResult::default();
            for dialog in self.reminder.pendingDialogs.clone() {
                match fits.fits_pending(&dialog) {
                    Some(shown) => result.pendingDialogs.push(shown),
                    None => {
                        result.more = true;
                        break;
                    }
                }
            }
            for record in self.reminder.handledDialogs.clone() {
                if !fits.fits_handled(&record) {
                    result.more = true;
                    break;
                }
                result.handledDialogs.push(record);
            }
            result.more |= self.reminder.more;
            result
        }
        fn forget_browser_dialog_session(&mut self, browser_ids: &[String]) {
            self.forgotten.extend(browser_ids.iter().cloned());
        }
        fn begin_browser_activity(&mut self, browser_id: &str, kind: BrowserActivity) -> Box<dyn BrowserActivityHandle> {
            self.activities.push(format!("{}:{}", browser_id, kind.activity.as_str()));
            Box::new(NoopActivityHandle)
        }
        fn notify_browser_agent_action(&mut self, browser_id: &str) {
            self.acted.push(browser_id.to_string());
        }
        fn on_browser_dialog_opened(&mut self, _browser_id: &str, _listener: Box<dyn BrowserDialogOpenListener>) -> Box<dyn FnOnce()> {
            self.opened_listeners += 1;
            Box::new(|| {})
        }
        fn navigate_browser(&mut self, _browser_id: &str, address: &str, options: NavigateOptions<'_>) -> NavigateOutcome {
            let mut options = options;
            let cancelled = options.on_cancelled.as_mut().map(|callback| {
                callback();
                true
            });
            let _ = options.local_file;
            NavigateOutcome { cancelled: cancelled.unwrap_or(false), state: BrowserTabSnapshot { url: address.to_string(), ..Default::default() } }
        }
        fn run_browser_history_navigation(&mut self, _browser_id: &str, _action: HistoryAction) -> HistoryNavigationOutcome {
            self.history_outcome
        }
        fn wait_for_browser_load(&mut self, _browser_id: &str, _state: &str, _timeout_ms: f64) -> Result<(), BrowserAutomationFailure> {
            match &self.load_error {
                Some(message) => Err(BrowserAutomationFailure::Other(message.clone())),
                None => Ok(()),
            }
        }
    }

    impl BrowserDialogRegistry for TestHost {
        fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome {
            self.sent.push(json!({ "dialogId": dialog_id, "response": dialog_response_value(response), "by": by.as_str() }));
            self.respond_outcome
        }
    }

    struct TestRun {
        controller: BrowserController,
        active: bool,
    }

    impl std::fmt::Debug for TestRun {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("TestRun")
        }
    }

    impl DesktopBrowserSubagentRun for TestRun {
        fn run(&self) -> &BrowserSubagentRun {
            &self.controller.run
        }
        fn profile(&self) -> Option<&str> {
            self.controller.profile.as_deref()
        }
        fn description(&self) -> Option<&str> {
            self.controller.description.as_deref()
        }
        fn assert_active(&self) -> Result<(), BrowserControlError> {
            if self.active {
                Ok(())
            } else {
                Err(BrowserControlError::new(BrowserControlErrorCode::BrowserSubagentUnavailable, "run finished"))
            }
        }
    }

    struct TestRuns(Vec<Rc<TestRun>>);

    impl BrowserSubagentRunLookup for TestRuns {
        fn lookup(&mut self, run: &BrowserSubagentRun) -> Option<Rc<dyn DesktopBrowserSubagentRun>> {
            for candidate in &self.0 {
                if candidate.controller.run == *run {
                    return Some(candidate.clone() as Rc<dyn DesktopBrowserSubagentRun>);
                }
            }
            None
        }
    }

    fn tab(tab_id: &str, browser_id: &str) -> BrowserTabSnapshot {
        BrowserTabSnapshot {
            tabId: tab_id.into(),
            browserId: browser_id.into(),
            active: true,
            url: "https://example.com/".into(),
            title: "Example".into(),
            loading: false,
            canGoBack: true,
            canGoForward: true,
            ..Default::default()
        }
    }

    fn ui_state(tabs: Vec<(&str, &str)>) -> BrowserUiState {
        BrowserUiState {
            turn_id: None,
            panel_visible: true,
            active_tab_id: tabs.first().map(|(tab_id, _)| tab_id.to_string()),
            tabs: tabs
                .into_iter()
                .map(|(tab_id, browser_id)| crate::apps::desktop::src::shared::browser_automation_ui::BrowserUiTab { tab_id: tab_id.into(), browser_id: browser_id.into() })
                .collect(),
            workspace_root: Some(None),
            permission_mode: Some("auto".into()),
            controlled_controller: None,
            controlled_tab_id: Some("t1".into()),
            controlled_lease_id: Some("lease-1".into()),
        }
    }

    fn dialog_response_value(response: &BrowserDialogResponse) -> Value {
        json!({ "accept": response.accept, "files": response.files, "text": response.text })
    }

    fn dialog(id: &str, kind: &str) -> BrowserPageDialog {
        BrowserPageDialog { dialog_id: id.into(), browser_id: "b1".into(), kind: kind.into(), origin: "https://example.com".into(), message: String::new(), default_value: None, answerer: "user".into(), accept: None, multiple: None, files: None, target: None, repeat: None, agent_choice: None }
    }

    #[core::prelude::v1::test]
    fn fits_pending_dialogs_into_the_room() {
        let dialog = json!({
            "dialogId": "dialog-1",
            "tabId": "tab-1",
            "kind": "file",
            "origin": "https://example.com/very/long/path",
            "message": "choose a file please",
            "answerer": "user",
            "accept": [".png", ".jpg", ".jpeg"],
            "files": ["/a/b/c.png"],
            "ageMs": 12
        });
        let room = json_size(&dialog) as isize;
        assert_eq!(fit_pending_dialog(&dialog, room), Some(dialog.clone()));
        let smaller = fit_pending_dialog(&dialog, room - 20).expect("shrunk");
        assert!(json_size(&smaller) as isize <= room - 20);
        assert_eq!(smaller["dialogId"], json!("dialog-1"));
        // The accept list keeps a leading prefix and ends with the remainder marker.
        let accept = smaller["accept"].as_array().unwrap();
        assert!(accept.last().unwrap().as_str().unwrap().contains("more"));
        assert!(accept.len() <= dialog["accept"].as_array().unwrap().len());
        assert_eq!(fit_pending_dialog(&dialog, 10), None);
    }

    #[core::prelude::v1::test]
    fn summarizes_upload_paths() {
        assert_eq!(summarize_upload_paths(&["/a.txt".into()]), "\"/a.txt\"");
        assert_eq!(summarize_upload_paths(&["/a.txt".into(), "/b c.txt".into()]), "\"/a.txt\", \"/b c.txt\"");
        let long = format!("/{}", "x".repeat(300));
        let summary = summarize_upload_paths(&[long]);
        assert!(summary.starts_with("\"/"));
        assert!(summary.ends_with("…\""));
        let many: Vec<String> = (0..5).map(|index| format!("/f{index}")).collect();
        let summary = summarize_upload_paths(&many);
        assert!(summary.starts_with("5 files ("));
        assert!(summary.ends_with(", and 2 more)"));
    }

    #[core::prelude::v1::test]
    fn builds_search_targets_and_rejects_oversized_queries() {
        let target = search_target("  rust lang  ", BrowserSearchEngine::Bing, 4096).unwrap();
        assert_eq!(target.url, "https://www.bing.com/search?q=rust+lang");
        assert_eq!(target.search_value(), Some(json!({ "engine": "bing" })));
        let error = search_target(&"x".repeat(1024), BrowserSearchEngine::Google, 100).unwrap_err();
        assert_eq!(error.code, BrowserErrorCode::InvalidRequest);
        assert_eq!(error.message, "query is too long for a Google results URL; shorten it.");
        assert!(!error.retryable);
    }

    #[core::prelude::v1::test]
    fn classifies_failures_like_the_ts_fallback_chain() {
        let (code, message, last) = classify_failure(&BrowserAutomationFailure::Automation(BrowserAutomationError::new(
            BrowserErrorCode::LocalFilePage,
            BROWSER_LOCAL_FILE_REFUSAL,
        )));
        assert_eq!(code, BrowserErrorCode::LocalFilePage);
        assert_eq!(message, BROWSER_LOCAL_FILE_REFUSAL);
        assert_eq!(last, None);
        let wait = BrowserWaitError::new(BrowserWaitEvidence { kind: json!("text"), value: "gone".into(), count: Some(0.0), scanTruncated: Some(false) });
        let (code, _, last) = classify_failure(&BrowserAutomationFailure::Wait(wait));
        assert_eq!(code, BrowserErrorCode::WaitTimeout);
        assert_eq!(last.unwrap().value, "gone");
        for (message, expected) in [
            ("Navigation timed out.", BrowserErrorCode::WaitTimeout),
            ("operation was Aborted", BrowserErrorCode::OperationAborted),
            ("failed to load URL", BrowserErrorCode::NavigationFailed),
            ("navigation to x", BrowserErrorCode::NavigationFailed),
            ("something odd", BrowserErrorCode::InternalError),
        ] {
            let (code, _, _) = classify_failure(&BrowserAutomationFailure::Other(message.to_string()));
            assert_eq!(code, expected, "{message}");
        }
        let failure = failure("tab.navigate", &BrowserAutomationFailure::Other("boom".into()));
        assert!(!failure.ok);
        assert_eq!(failure.operation, "tab.navigate");
        assert_eq!(failure.fields.error.as_ref().unwrap().to_value(), json!({ "code": "INTERNAL_ERROR", "message": "boom" }));
    }

    #[core::prelude::v1::test]
    fn redacts_local_file_tabs() {
        let tab = BrowserTabSnapshot { url: "file:///secret".into(), title: "secret".into(), urlTruncated: Some(true), error: Some("boom".into()), ..Default::default() };
        assert_eq!(redact_local_file_tab(&tab, false), tab);
        let redacted = redact_local_file_tab(&tab, true);
        assert_eq!(redacted.url, "");
        assert_eq!(redacted.title, "");
        assert_eq!(redacted.urlTruncated, None);
        assert_eq!(redacted.error.as_deref(), Some("Navigation failed."));
        let clean = BrowserTabSnapshot { url: "file:///x".into(), ..Default::default() };
        assert_eq!(redact_local_file_tab(&clean, true).error, None);
        assert!(is_local_file_tab(&clean, false, false));
        assert!(!is_local_file_tab(&clean, true, false));
        assert!(is_local_file_tab(&BrowserTabSnapshot::default(), false, true));
        assert!(!is_local_file_tab(&BrowserTabSnapshot { url: "https://x".into(), ..Default::default() }, false, false));
    }

    #[core::prelude::v1::test]
    fn slices_strings_like_javascript() {
        assert_eq!(js_slice("héllo", 0, 2), "hé");
        assert_eq!(js_slice("abc", 1, 10), "bc");
        assert_eq!(js_slice("abc", 5, 6), "");
        assert_eq!(js_length("héllo"), 5);
        assert_eq!(js_trim("\u{a0} x \u{3000}"), "x");
        assert_eq!(json_size(&json!({"a": 1})), 8);
    }

    #[core::prelude::v1::test]
    fn maps_history_outcomes_to_errors() {
        assert_eq!(history_navigation_error(HistoryNavigationOutcome::default()), None);
        let cancelled = history_navigation_error(HistoryNavigationOutcome { cancelled: true, undetermined: false }).unwrap();
        assert_eq!(cancelled.code, BrowserErrorCode::NavigationFailed);
        assert_eq!(cancelled.message, LEAVE_PENDING_MESSAGE);
        let undetermined = history_navigation_error(HistoryNavigationOutcome { cancelled: false, undetermined: true }).unwrap();
        assert_eq!(undetermined.message, NAVIGATION_UNDETERMINED_MESSAGE);
    }

    #[core::prelude::v1::test]
    fn refuses_waiting_pages_and_blocking_dialogs() {
        assert_eq!(refuse_waiting_page(None, &[]), None);
        let answering = AnsweringBrowserDialog { dialogId: "d1".into(), kind: "file".into(), by: "user".into() };
        let user = refuse_waiting_page(Some(&answering), &[]).unwrap();
        assert_eq!(user.code, BrowserErrorCode::WaitingForUser);
        assert!(user.retryable);
        assert!(user.message.contains("file dialog d1"));
        let agent = AnsweringBrowserDialog { by: "agent".into(), ..answering };
        assert_eq!(refuse_waiting_page(Some(&agent), &[]).unwrap().code, BrowserErrorCode::DialogOpen);
        let permissions = refuse_waiting_page(None, &[BrowserSitePermission::Camera, BrowserSitePermission::Camera, BrowserSitePermission::Microphone]).unwrap();
        assert_eq!(permissions.code, BrowserErrorCode::WaitingForUser);
        assert!(permissions.message.contains("(camera, microphone)"));
        let error = refuse_blocked_page(&[dialog("d2", "alert")]).unwrap();
        assert_eq!(error.code, BrowserErrorCode::DialogOpen);
        assert!(error.message.starts_with("The page is showing an alert dialog (dialogId d2)"));
        assert!(refuse_blocked_page(&[dialog("d3", "confirm")]).unwrap().message.starts_with("The page is showing a confirm dialog"));
        assert_eq!(refuse_blocked_page(&[]), None);
    }

    #[core::prelude::v1::test]
    fn validates_dialog_responses() {
        let file = dialog("d1", "file");
        assert_eq!(validate_dialog_response(None, "b1", "d1", None, true, None).unwrap_err().code, BrowserErrorCode::DialogNotFound);
        assert_eq!(validate_dialog_response(Some(&file), "b2", "d1", None, true, None).unwrap_err().code, BrowserErrorCode::DialogNotFound);
        let text = validate_dialog_response(Some(&file), "b1", "d1", Some("x"), true, None).unwrap_err();
        assert_eq!(text.code, BrowserErrorCode::InvalidRequest);
        assert_eq!(text.message, "text only applies to prompt dialogs.");
        assert_eq!(validate_dialog_response(Some(&file), "b1", "d1", None, true, None).unwrap_err().message, "files is required to accept a file dialog.");
        assert_eq!(
            validate_dialog_response(Some(&file), "b1", "d1", None, true, Some(&["/a".into(), "/b".into()])).unwrap_err().message,
            "This file input accepts one file; send a single path in files."
        );
        assert!(validate_dialog_response(Some(&file), "b1", "d1", None, true, Some(&["/a".into()])).is_ok());
        let multiple = BrowserPageDialog { multiple: Some(true), ..file.clone() };
        assert!(validate_dialog_response(Some(&multiple), "b1", "d1", None, true, Some(&["/a".into(), "/b".into()])).is_ok());
        let upload = BrowserPageDialog { kind: "upload".into(), ..file.clone() };
        assert_eq!(validate_dialog_response(Some(&upload), "b1", "d1", None, false, None).unwrap_err().code, BrowserErrorCode::WaitingForUser);
        let download = BrowserPageDialog { kind: "download".into(), ..file.clone() };
        assert_eq!(validate_dialog_response(Some(&download), "b1", "d1", None, false, None).unwrap_err().code, BrowserErrorCode::DialogNotFound);
        let prompt = BrowserPageDialog { kind: "prompt".into(), ..file };
        assert!(validate_dialog_response(Some(&prompt), "b1", "d1", Some("hi"), true, None).is_ok());
        assert_eq!(dialog_response(true, None, Some("hi")).text.as_deref(), Some("hi"));
        assert_eq!(dialog_response(false, None, Some("hi")).text, None);
        assert_eq!(dialog_response(true, Some(vec!["/a".into()]), None).files, Some(vec!["/a".to_string()]));
    }

    #[core::prelude::v1::test]
    fn maps_respond_outcomes() {
        assert_eq!(respond_outcome_error(DialogRespondOutcome::Answered, "d1"), None);
        assert_eq!(respond_outcome_error(DialogRespondOutcome::UserOnly, "d1").unwrap().code, BrowserErrorCode::WaitingForUser);
        let missing = respond_outcome_error(DialogRespondOutcome::NotFound, "d1").unwrap();
        assert_eq!(missing.code, BrowserErrorCode::DialogNotFound);
        assert!(missing.message.contains("\"d1\" is no longer pending"));
        assert_eq!(DialogRespondOutcome::UserOnly.as_str(), "user-only");
        assert_eq!(DialogRespondOutcome::NotFound.as_str(), "not-found");
        assert_eq!(DialogRespondOutcome::Answered.as_str(), "answered");
    }

    #[core::prelude::v1::test]
    fn decides_upload_approvals() {
        let trusted = BrowserUploadDecision::Ok { path: "/w/a.txt".into(), needs_approval: false };
        let untrusted = BrowserUploadDecision::Ok { path: "/o/b.txt".into(), needs_approval: true };
        assert_eq!(upload_approval(&[trusted.clone()]), UploadApproval::Decided { paths: vec!["/w/a.txt".into()], needsApproval: false });
        assert_eq!(upload_approval(&[trusted, untrusted]), UploadApproval::Decided { paths: vec!["/w/a.txt".into(), "/o/b.txt".into()], needsApproval: true });
        assert_eq!(upload_approval(&[BrowserUploadDecision::Deny { reason: "nope".into() }]), UploadApproval::Invalid("Cannot upload: nope".into()));
        struct Recorder {
            calls: Vec<(String, BrowserDialogResponse, BrowserDialogAnswerer)>,
            outcome: DialogRespondOutcome,
        }
        impl BrowserDialogRegistry for Recorder {
            fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome {
                self.calls.push((dialog_id.to_string(), response.clone(), by));
                self.outcome
            }
        }
        let mut recorder = Recorder { calls: Vec::new(), outcome: DialogRespondOutcome::Answered };
        let mut attach = AttachApprovedFiles { dialog_id: "d1".into(), files: vec!["/o/b.txt".into()] };
        let answer = BrowserDialogResponse { accept: true, ..Default::default() };
        attach.answer(Some(&answer), &mut recorder).unwrap();
        assert_eq!(recorder.calls[0].0, "d1");
        assert_eq!(recorder.calls[0].1.files, Some(vec!["/o/b.txt".to_string()]));
        assert_eq!(recorder.calls[0].2, BrowserDialogAnswerer::Agent);
        let dismiss = BrowserDialogResponse { accept: false, ..Default::default() };
        attach.answer(Some(&dismiss), &mut recorder).unwrap();
        assert_eq!(recorder.calls[1].2, BrowserDialogAnswerer::User);
        attach.answer(None, &mut recorder).unwrap();
        assert_eq!(recorder.calls.len(), 2);
        recorder.outcome = DialogRespondOutcome::NotFound;
        let mut attach = AttachApprovedFiles { dialog_id: "d1".into(), files: vec!["/o/b.txt".into()] };
        let error = attach.answer(Some(&answer), &mut recorder).unwrap_err();
        assert_eq!(error, "the file dialog closed before the approved files could be attached");
    }

    #[core::prelude::v1::test]
    fn maps_device_profiles_and_local_file_policy() {
        let profiles = browser_device_profiles_value();
        assert_eq!(profiles.len(), crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES.len());
        assert_eq!(profiles[0]["profileId"], json!("responsive"));
        assert_eq!(profiles[0]["orientation"], json!("portrait"));
        assert_eq!((profiles[0]["width"].clone(), profiles[0]["height"].clone()), (json!(393), json!(852)));
        for (profile, source) in profiles.iter().zip(crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES) {
            if source.mobile {
                assert_eq!(profile["width"], json!(source.width));
                assert_eq!(profile["height"], json!(source.height));
                assert_eq!(profile["orientation"], json!("portrait"));
            } else {
                assert_eq!(profile["width"], json!(source.height));
                assert_eq!(profile["height"], json!(source.width));
                assert_eq!(profile["orientation"], json!("landscape"));
            }
            assert_eq!(profile["deviceScaleFactor"], json!(source.device_scale_factor));
            assert_eq!(profile["touch"], json!(source.touch));
        }
    }

    #[core::prelude::v1::test]
    fn joins_snapshots_and_hides_unowned_control() {
        let mut host = TestHost { states: vec![BrowserStateEntry { browserId: "b1".into(), generation: 7.0, state: BrowserTabSnapshot { title: "Native".into(), favicon: Some("icon".into()), renderable: Some(true), ..tab("t1", "b1") } }], ..TestHost::default() };
        let mut leases = BTreeMap::new();
        let ui = ui_state(vec![("t1", "b1"), ("t2", "b2")]);
        let snapshot = join_browser_snapshot(&mut host, &mut leases, true, None, &ui);
        assert_eq!(snapshot.activeTabId.as_deref(), Some("t1"));
        assert_eq!(snapshot.visibleTabId.as_deref(), Some("t1"));
        assert_eq!(snapshot.tabs.len(), 2);
        assert_eq!(snapshot.tabs[0].title, "Native");
        assert_eq!(snapshot.tabs[0].generation, 7.0);
        assert_eq!(snapshot.tabs[0].favicon, None);
        assert_eq!(snapshot.tabs[0].renderable, None);
        assert!(snapshot.tabs[0].active);
        assert!(snapshot.tabs[0].visible);
        assert_eq!(snapshot.tabs[1].generation, 0.0);
        assert_eq!(snapshot.tabs[1].url, "https://fallback");
        assert_eq!(leases.get("t1").map(String::as_str), Some("lease-1"));
        assert_eq!(leases.get("t2"), None);

        let requested = BrowserController { run: BrowserSubagentRun { agent_id: "other".into(), generation: 1, turn_id: 1 }, profile: None, description: None };
        let owned = BrowserController { run: BrowserSubagentRun { agent_id: "me".into(), generation: 1, turn_id: 2 }, profile: None, description: None };
        let mut controlled = ui.clone();
        controlled.controlled_controller = Some(requested.clone());
        let hidden = join_browser_snapshot(&mut host, &mut leases, true, Some(&owned), &controlled);
        assert_eq!(hidden.activeTabId, None);
        assert!(hidden.tabs.iter().all(|tab| !tab.active));
        let shown = join_browser_snapshot(&mut host, &mut leases, true, Some(&requested), &controlled);
        assert_eq!(shown.activeTabId.as_deref(), Some("t1"));
        let mut panel_hidden = ui;
        panel_hidden.panel_visible = false;
        let snapshot = join_browser_snapshot(&mut host, &mut leases, false, None, &panel_hidden);
        assert_eq!(snapshot.visibleTabId, None);
        assert!(!snapshot.available);
        assert!(!snapshot.tabs[0].visible);
    }

    #[core::prelude::v1::test]
    fn attaches_the_window_and_routes_ui_responses() {
        let mut host = TestHost::default();
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        assert!(host.rejected.is_empty());
        assert_eq!(host.closed_registered, vec![5]);
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 6 }));
        assert_eq!(host.rejected, vec!["Browser renderer was replaced.".to_string()]);
        assert!(is_browser_automation_renderer(&mut host, &BrowserRendererContents { id: 6 }));
        assert!(!is_browser_automation_renderer(&mut host, &BrowserRendererContents { id: 5 }));
        on_browser_automation_window_closed(&mut host, 5);
        assert!(host.window.is_some());
        on_browser_automation_window_closed(&mut host, 6);
        assert!(host.window.is_none());
        assert_eq!(host.rejected.last().unwrap(), "Browser renderer is unavailable.");

        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 9 }));
        // `error` is optional but must be a string when present (TS `Type.Optional(Type.String())`).
        let response = json!({ "requestId": 3, "ok": false });
        host.pending_requests.insert(3);
        handle_browser_ui_response(&mut host, &BrowserRendererContents { id: 9 }, &response);
        assert!(host.responses.contains_key(&3));
        assert!(host.pending_requests.is_empty());
        let invalid = json!({ "requestId": 4, "ok": "yes" });
        handle_browser_ui_response(&mut host, &BrowserRendererContents { id: 9 }, &invalid);
        // The settled response for 3 is kept; the invalid payload adds nothing.
        assert_eq!(host.responses.len(), 1);
        assert!(!host.responses.contains_key(&4));
        host.pending_requests.insert(5);
        handle_browser_ui_response(&mut host, &BrowserRendererContents { id: 1 }, &json!({ "requestId": 5, "ok": false, "error": "x" }));
        assert_eq!(host.pending_requests.len(), 1);
        assert!(!host.responses.contains_key(&5));
    }

    #[core::prelude::v1::test]
    fn requests_ui_and_validates_ownership() {
        let mut host = TestHost::default();
        let mut runs = TestRuns(vec![]);
        let missing = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err();
        assert_eq!(missing.code(), Some(BrowserErrorCode::BrowserUnavailable));
        assert_eq!(missing.message(), "Browser renderer is unavailable.");

        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        // The timeout call above was request 1; the seeded answers start at 2.
        let timed_out = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err();
        assert_eq!(timed_out.code(), Some(BrowserErrorCode::BrowserUnavailable));
        assert_eq!(timed_out.message(), "Browser renderer did not answer in time.");
        assert!(matches!(timed_out, BrowserAutomationFailure::Automation(ref error) if error.retryable));

        host.responses.insert(2, as_browser_ui_response(&json!({ "requestId": 2, "ok": false, "error": "nope" })).unwrap());
        let rejected = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err();
        assert_eq!(rejected.message(), "nope");
        assert_eq!(rejected.code(), Some(BrowserErrorCode::BrowserUnavailable));

        host.responses.insert(3, as_browser_ui_response(&json!({ "requestId": 3, "ok": false, "error": "gone" })).unwrap());
        let release = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::ReleaseTab { tab_id: "t1".into(), expected_lease_id: "l1".into() }, None, false).unwrap_err();
        assert_eq!(release.code(), Some(BrowserErrorCode::TabNotActive));

        host.responses.insert(4, as_browser_ui_response(&json!({ "requestId": 4, "ok": false })).unwrap());
        assert_eq!(request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err().message(), "Browser renderer rejected the operation.");

        let state = ui_state(vec![("t1", "b1")]);
        let state_value = browser_ui_state_value(&state);
        host.responses.insert(5, as_browser_ui_response(&json!({ "requestId": 5, "ok": true, "state": state_value })).unwrap());
        let answered = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap();
        assert_eq!(answered.tabs.len(), 1);

        host.await_outcome = Some(UiRequestOutcome::Aborted);
        let aborted = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err();
        assert_eq!(aborted.code(), Some(BrowserErrorCode::OperationAborted));
        assert_eq!(aborted.message(), "Browser operation was aborted.");
        let stop = AutomationStop::new();
        stop.abort();
        let aborted = request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, Some(&stop), false).unwrap_err();
        assert_eq!(aborted.code(), Some(BrowserErrorCode::OperationAborted));
        assert_eq!(aborted.message(), "Browser operation was aborted.");

        // A stored run that no longer resolves is unavailable.
        let controller = BrowserController { run: BrowserSubagentRun { agent_id: "a".into(), generation: 1, turn_id: 1 }, profile: None, description: None };
        host.context = Some(RequestContext { sessionId: Some("s1".into()), run: Some(controller.clone()), ..RequestContext::default() });
        assert_eq!(request_browser_ui(&mut host, &mut runs, BrowserUiCommand::GetState, None, false).unwrap_err().code(), Some(BrowserErrorCode::BrowserSubagentUnavailable));
    }

    fn browser_ui_state_value(state: &BrowserUiState) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("turnId".into(), json!(state.turn_id));
        object.insert("panelVisible".into(), json!(state.panel_visible));
        object.insert("activeTabId".into(), json!(state.active_tab_id));
        object.insert(
            "tabs".into(),
            Value::Array(state.tabs.iter().map(|tab| json!({ "tabId": tab.tab_id, "browserId": tab.browser_id })).collect()),
        );
        // Optional fields are omitted when absent, like the TS object literal.
        if let Some(root) = &state.workspace_root {
            object.insert("workspaceRoot".into(), json!(root));
        }
        if let Some(mode) = &state.permission_mode {
            object.insert("permissionMode".into(), json!(mode));
        }
        if let Some(controller) = &state.controlled_controller {
            object.insert("controlledController".into(), browser_controller_to_value(controller));
        }
        if let Some(tab) = &state.controlled_tab_id {
            object.insert("controlledTabId".into(), json!(tab));
        }
        if let Some(lease) = &state.controlled_lease_id {
            object.insert("controlledLeaseId".into(), json!(lease));
        }
        Value::Object(object)
    }

    #[core::prelude::v1::test]
    fn dispatches_reads_and_rejects_bad_protocol() {
        let mut host = TestHost::default();
        let mut announce: Announce<'_> = &mut |_: &mut dyn BrowserAutomationHost, _: &str| -> Option<Box<dyn BrowserActivityHandle>> { None };
        let bad = BrowserRunRequest { protocol: "kimi.browser/0".into(), operation: "browser.get_history".into(), input: serde_json::Map::new() };
        let result = dispatch_browser_automation(&mut host, &bad, None, &mut announce);
        assert!(!result.ok);
        assert_eq!(result.fields.error.unwrap().code, BrowserErrorCode::InvalidRequest);

        let history_entry = crate::apps::desktop::src::shared::browser_data_records::BrowserHistoryEntry {
            id: "h1".into(),
            url: "https://example.com".into(),
            title: "Example".into(),
            favicon: Some("icon".into()),
            visited_at: 1.0,
        };
        let mut file_entry = history_entry.clone();
        file_entry.id = "h2".into();
        file_entry.url = "file:///secret".into();
        host.data = BrowserDataSnapshot { history: vec![history_entry, file_entry], preferences: BrowserPreferences::defaults(), defaultUserAgent: String::new(), agentDownloads: None };
        let request = BrowserRunRequest { protocol: BROWSER_AUTOMATION_PROTOCOL.into(), operation: "browser.get_history".into(), input: serde_json::Map::new() };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert!(result.ok);
        let history = result.fields.history.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0]["id"], json!("h1"));
        assert!(history[0].get("favicon").is_none());

        host.downloads.clear();
        let request = BrowserRunRequest { operation: "browser.get_downloads".into(), ..request };
        assert!(dispatch_browser_automation(&mut host, &request, None, &mut announce).ok);

        let request = BrowserRunRequest { operation: "browser.get_device_profiles".into(), ..request };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert_eq!(result.fields.deviceProfiles.unwrap().as_array().unwrap().len(), crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES.len());

        let request = BrowserRunRequest { operation: "browser.unknown".into(), ..request };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().code, BrowserErrorCode::InvalidRequest);
    }

    #[core::prelude::v1::test]
    fn dispatches_history_navigation_and_wait_errors() {
        let state = || browser_ui_state_value(&ui_state(vec![("t1", "b1")]));
        let mut host = TestHost::default();
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        host.states = vec![BrowserStateEntry { browserId: "b1".into(), state: tab("t1", "b1"), generation: 1.0 }];
        for id in 1..=7u64 {
            host.responses.insert(id, as_browser_ui_response(&json!({ "requestId": id, "ok": true, "state": state() })).unwrap());
        }
        let mut announce: Announce<'_> = &mut |_: &mut dyn BrowserAutomationHost, _: &str| -> Option<Box<dyn BrowserActivityHandle>> { None };
        let base = BrowserRunRequest { protocol: BROWSER_AUTOMATION_PROTOCOL.into(), operation: "tab.go_back".into(), input: json!({ "tabId": "t1" }).as_object().unwrap().clone() };
        host.history_outcome = HistoryNavigationOutcome { cancelled: true, undetermined: true };
        let result = dispatch_browser_automation(&mut host, &base, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().message, LEAVE_PENDING_MESSAGE);
        host.history_outcome = HistoryNavigationOutcome { cancelled: false, undetermined: true };
        let result = dispatch_browser_automation(&mut host, &base, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().message, NAVIGATION_UNDETERMINED_MESSAGE);
        host.history_outcome = HistoryNavigationOutcome::default();
        let result = dispatch_browser_automation(&mut host, &base, None, &mut announce);
        assert!(result.ok, "{:?}", result.fields.error);

        // tab.wait_for_load maps the wait error text.
        let mut host = TestHost::default();
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        host.states = vec![BrowserStateEntry { browserId: "b1".into(), state: tab("t1", "b1"), generation: 1.0 }];
        host.responses.insert(1, as_browser_ui_response(&json!({ "requestId": 1, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        host.load_error = Some("Navigation timed out".into());
        let request = BrowserRunRequest { operation: "tab.wait_for_load".into(), input: json!({ "tabId": "t1", "state": "complete" }).as_object().unwrap().clone(), ..base.clone() };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().code, BrowserErrorCode::WaitTimeout);
        host.responses.insert(2, as_browser_ui_response(&json!({ "requestId": 2, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        host.load_error = Some("Navigation aborted".into());
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().code, BrowserErrorCode::OperationAborted);
        host.responses.insert(3, as_browser_ui_response(&json!({ "requestId": 3, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        host.load_error = Some("load failed".into());
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert_eq!(result.fields.error.unwrap().code, BrowserErrorCode::NavigationFailed);
    }

    #[core::prelude::v1::test]
    fn responds_to_dialogs_and_rejects_uploads() {
        let mut host = TestHost::default();
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        host.dialogs = vec![dialog("d1", "prompt")];
        host.states = vec![BrowserStateEntry { browserId: "b1".into(), state: tab("t1", "b1"), generation: 1.0 }];
        let mut announce: Announce<'_> = &mut |_: &mut dyn BrowserAutomationHost, _: &str| -> Option<Box<dyn BrowserActivityHandle>> { None };
        for id in 1..=4u64 {
            host.responses.insert(id, as_browser_ui_response(&json!({ "requestId": id, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        }
        let request = BrowserRunRequest { protocol: BROWSER_AUTOMATION_PROTOCOL.into(), operation: "page.dialog.respond".into(), input: json!({ "tabId": "t1", "dialogId": "d1", "accept": true, "text": "hi" }).as_object().unwrap().clone() };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        assert!(result.ok, "{:?}", result.fields.error);
        assert_eq!(result.fields.dialog.unwrap(), json!({ "dialogId": "d1", "kind": "prompt", "outcome": "accepted" }));
        assert_eq!(host.sent[0]["by"], json!("agent"));
        assert_eq!(host.sent[0]["response"]["text"], json!("hi"));

        let upload = dialog("d2", "upload");
        host.dialogs = vec![upload];
        host.responses.insert(3, as_browser_ui_response(&json!({ "requestId": 3, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        let request = BrowserRunRequest { input: json!({ "tabId": "t1", "dialogId": "d2", "accept": true }).as_object().unwrap().clone(), ..request };
        let result = dispatch_browser_automation(&mut host, &request, None, &mut announce);
        let error = result.fields.error.unwrap();
        assert_eq!(error.code, BrowserErrorCode::WaitingForUser);
        assert_eq!(error.message, "Only the user can approve an upload. It is shown to the user; ask them instead of retrying.");
    }

    #[core::prelude::v1::test]
    fn folds_browser_events_into_the_result() {
        let mut host = TestHost::default();
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        let plain = BrowserRunResult { ok: true, operation: "tab.get_state".into(), fields: BrowserRunFields::default() };
        assert_eq!(with_browser_events(&mut host, plain.clone(), None), plain);

        host.pending_events = true;
        host.pending_dialogs = vec![json!({ "dialogId": "d1", "tabId": "t1", "kind": "alert", "origin": "o", "message": "m", "answerer": "agent", "ageMs": 1 })];
        host.notices = vec!["first notice".into(), "second notice".into()];
        host.records = vec![json!({ "id": "r2", "settledAt": 20 }), json!({ "id": "r1", "settledAt": 10 })];
        host.queued = true;
        // The event sections are keyed by the tabs of the result; TS tests always
        // come from a controlled tab, so the plain result carries one here.
        let with_tab = BrowserRunResult {
            ok: true,
            operation: "tab.get_state".into(),
            fields: BrowserRunFields::tab(tab("t1", "b1")),
        };
        let result = with_browser_events(&mut host, with_tab, None);
        assert_eq!(result.fields.pendingDialogs.unwrap().len(), 1);
        assert_eq!(result.fields.handledDialogs.unwrap()[0]["id"], json!("r1"));
        let notices = result.fields.notices.unwrap();
        assert_eq!(notices[0], "first notice");
        assert!(notices.iter().any(|notice| notice.starts_with("More browser events are queued")));

        let mut host = TestHost::default();
        host.pending_events = true;
        let listing = BrowserRunResult { ok: true, operation: "page.dialog.get".into(), fields: BrowserRunFields::default() };
        assert_eq!(with_browser_events(&mut host, listing, None).fields.pendingDialogs, Some(vec![]));

        // The room is clamped between EVENT_OUTPUT_MIN and EVENT_OUTPUT_MAX.
        let unbounded = BrowserRunResult { ok: true, operation: "x".into(), fields: BrowserRunFields::default() };
        assert_eq!(event_room(&unbounded), EVENT_OUTPUT_MAX as isize);
        let tiny = BrowserRunResult { ok: true, operation: "x".into(), fields: BrowserRunFields { text: Some(json!({ "maxChars": 10 })), ..BrowserRunFields::default() } };
        assert_eq!(event_room(&tiny), EVENT_OUTPUT_MIN as isize);
        let huge = BrowserRunResult { ok: true, operation: "x".into(), fields: BrowserRunFields { elements: Some(json!({ "maxChars": 1_000_000 })), ..BrowserRunFields::default() } };
        assert_eq!(event_room(&huge), EVENT_OUTPUT_MAX as isize);
    }

    #[core::prelude::v1::test]
    fn collects_and_forgets_dialog_reminders() {
        let mut host = TestHost::default();
        assert_eq!(collect_browser_dialog_reminder(&mut host, "s1"), None);
        host.reminder = TakeBrowserDialogReminderResult {
            pendingDialogs: vec![json!({ "dialogId": "d1", "tabId": "t1", "kind": "alert", "origin": "o", "message": "m", "answerer": "agent", "ageMs": 1 })],
            handledDialogs: vec![],
            more: false,
        };
        assert_eq!(collect_browser_dialog_reminder(&mut host, "s1"), None);
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        host.responses.insert(1, as_browser_ui_response(&json!({ "requestId": 1, "ok": true, "state": browser_ui_state_value(&ui_state(vec![("t1", "b1")])) })).unwrap());
        let mut budget = ReminderBudget::default();
        assert!(budget.fits_handled(&json!({ "id": "r1" })));
        assert_eq!(budget.fits_pending(&json!({ "dialogId": "d1", "tabId": "t1" })), Some(json!({ "dialogId": "d1", "tabId": "t1" })));
        host.states = vec![BrowserStateEntry { browserId: "b1".into(), state: tab("t1", "b1"), generation: 1.0 }];
        let reminder = collect_browser_dialog_reminder(&mut host, "s1").unwrap();
        assert_eq!(reminder.tabs.len(), 1);
        assert_eq!(reminder.tabs[0].tab_id, "t1");
        assert_eq!(reminder.tabs[0].url, "https://example.com/");
        assert_eq!(reminder.pending_dialogs.len(), 1);

        // No browser of the session is registered, so nothing is forgotten.
        let mut host = TestHost::default();
        forget_session_browser_dialogs(&mut host, "s1");
        assert!(host.forgotten.is_empty());
    }

    #[core::prelude::v1::test]
    fn runs_under_the_session_context_and_restores_it() {
        let mut host = TestHost::default();
        let previous = RequestContext { sessionId: Some("old".into()), ..RequestContext::default() };
        host.context = Some(previous.clone());
        // With a session the dispatcher first refreshes the UI state (request 1),
        // which needs the renderer window attached.
        attach_browser_automation_window(&mut host, Box::new(TestWindow { id: 5 }));
        host.responses.insert(1, as_browser_ui_response(&json!({ "requestId": 1, "ok": true, "state": browser_ui_state_value(&ui_state(vec![])) })).unwrap());
        let request = BrowserRunRequest { protocol: BROWSER_AUTOMATION_PROTOCOL.into(), operation: "browser.get_downloads".into(), input: serde_json::Map::new() };
        let result = run_browser_automation(&mut host, request, None, Some("s1".into()), None, Some(1024.0));
        assert!(result.ok);
        assert_eq!(host.context, Some(previous));
    }

    #[core::prelude::v1::test]
    fn stores_only_the_run_fields_of_the_context() {
        let context = RequestContext::for_run(Some("s1".into()), None, Some(1024.0));
        assert_eq!(
            context.stored(),
            RequestContext { sessionId: Some("s1".into()), run: None, revision: None, workspaceRoot: None, permissionMode: None, imageMaxEdgePx: Some(1024.0) }
        );
        assert_eq!(RequestContext::default().stored(), RequestContext::default());
    }

    #[core::prelude::v1::test]
    fn serializes_ui_messages_like_the_renderer_expects() {
        let controller = BrowserController { run: BrowserSubagentRun { agent_id: "a1".into(), generation: 2, turn_id: 3 }, profile: Some("work".into()), description: None };
        assert_eq!(browser_controller_to_value(&controller), json!({ "run": { "agentId": "a1", "generation": 2, "turnId": 3 }, "profile": "work" }));
        let cancel = BrowserUiRequestMessage { request_id: 7, directive: BrowserUiDirective::Cancel, session_id: Some("s1".into()), controller: None };
        assert_eq!(cancel.to_value(), json!({ "requestId": 7, "cancel": true, "sessionId": "s1" }));
        let command = BrowserUiRequestMessage {
            request_id: 8,
            directive: BrowserUiDirective::Command(BrowserUiCommand::ReleaseTab { tab_id: "t1".into(), expected_lease_id: "l1".into() }),
            session_id: None,
            controller: Some(controller),
        };
        let value = command.to_value();
        assert_eq!(value["command"], json!({ "action": "release_tab", "tabId": "t1", "expectedLeaseId": "l1" }));
        assert_eq!(value["controller"]["run"]["agentId"], json!("a1"));
        assert_eq!(browser_ui_command_to_value(&BrowserUiCommand::GetState), json!({ "action": "get_state" }));
    }

    #[core::prelude::v1::test]
    fn maps_wait_for_load_and_dialog_control_errors() {
        assert_eq!(wait_for_load_error("Timed out waiting").code, BrowserErrorCode::WaitTimeout);
        assert_eq!(wait_for_load_error("navigation aborted").code, BrowserErrorCode::OperationAborted);
        assert_eq!(wait_for_load_error("load failed").code, BrowserErrorCode::NavigationFailed);
        let message = dialog_control_failure_message("boom");
        assert!(message.starts_with("The browser could not take over the page's file chooser"));
        assert!(message.ends_with("boom"));
        let blocked = interrupted_by_dialog("page.visual.click", &BrowserDialogOpened { dialogId: "d1".into(), kind: "alert".into() });
        assert!(blocked.fields.notices.unwrap()[0].contains("opened an alert dialog (dialogId d1)"));
        let confirm = interrupted_by_dialog("page.visual.click", &BrowserDialogOpened { dialogId: "d2".into(), kind: "confirm".into() });
        assert!(confirm.fields.notices.unwrap()[0].contains("opened a confirm dialog"));
        let prompt = dialog("d1", "prompt");
        assert_eq!(dialog_outcome_value(&prompt, false), json!({ "dialogId": "d1", "kind": "prompt", "outcome": "dismissed" }));
        assert_eq!(dialog_outcome_value(&prompt, true)["outcome"], json!("accepted"));
        assert_eq!(dialog_outcome_value(&dialog("d1", "alert"), false)["outcome"], json!("accepted"));
    }

    #[core::prelude::v1::test]
    fn checks_control_and_page_requirements() {
        let snapshot_tab = tab("t1", "b1");
        assert!(require_controlled(&snapshot_tab, Some("lease-1")).is_ok());
        assert_eq!(require_controlled(&snapshot_tab, None).unwrap_err().code, BrowserErrorCode::TabNotActive);
        let inactive = BrowserTabSnapshot { active: false, ..snapshot_tab.clone() };
        assert_eq!(require_controlled(&inactive, Some("lease-1")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        assert_eq!(validate_control(&snapshot_tab, Some("lease-1"), &snapshot_tab, Some("lease-1")), Ok(()));
        assert_eq!(validate_control(&snapshot_tab, Some("lease-1"), &snapshot_tab, Some("lease-2")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        let other = BrowserTabSnapshot { browserId: "b2".into(), ..snapshot_tab.clone() };
        assert_eq!(validate_control(&snapshot_tab, Some("lease-1"), &other, Some("lease-1")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        assert_eq!(require_loaded_page(&snapshot_tab), Ok(()));
        assert_eq!(require_loaded_page(&BrowserTabSnapshot::default()).unwrap_err().message, "Browser tab has no loaded page.");
        let failed = BrowserTabSnapshot { error: Some("boom".into()), ..snapshot_tab.clone() };
        assert_eq!(require_loaded_page(&failed).unwrap_err().message, "boom");
        let snapshot = BrowserSnapshot { tabs: vec![snapshot_tab], ..Default::default() };
        assert_eq!(find_tab(&snapshot, "t1").unwrap().browserId, "b1");
        assert_eq!(find_tab(&snapshot, "t9").unwrap_err().message, "Browser tab \"t9\" does not exist.");
    }

    #[core::prelude::v1::test]
    fn formats_results_and_evidence() {
        let tab = BrowserTabSnapshot { url: "file:///secret".into(), ..tab("t1", "b1") };
        let mut host = TestHost::default();
        let result = success(&mut host, "tab.get_state", BrowserRunFields::tab(tab));
        let value = result.to_value();
        assert_eq!(value["tab"]["url"], json!(""));
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["operation"], json!("tab.get_state"));
        let error = failure("tab.reload", &BrowserAutomationFailure::Other("boom".into()));
        let value = error.to_value();
        assert_eq!(value["error"]["code"], json!("INTERNAL_ERROR"));
        let evidence = BrowserWaitEvidence { kind: json!("locator"), value: "Go".into(), count: Some(2.0), scanTruncated: Some(true) };
        assert_eq!(browser_wait_evidence_value(&evidence), json!({ "kind": "locator", "value": "Go", "count": 2, "scanTruncated": true }));
        // Present optional values are kept, even when zero or false.
        let quiet = BrowserWaitEvidence { count: Some(0.0), scanTruncated: Some(false), ..evidence };
        assert_eq!(browser_wait_evidence_value(&quiet), json!({ "kind": "locator", "value": "Go", "count": 0, "scanTruncated": false }));
        // Absent ones are omitted.
        let absent = BrowserWaitEvidence { count: None, scanTruncated: None, ..quiet };
        assert_eq!(browser_wait_evidence_value(&absent), json!({ "kind": "locator", "value": "Go" }));
    }

    #[core::prelude::v1::test]
    fn refuses_local_pages_and_maps_saved_directories() {
        assert!(is_agent_local_file_address(&mut TestHost::default(), "/tmp/a.html") == false);
        assert!(starts_with_ignore_case("FILE:///x", "file:"));
        assert!(!starts_with_ignore_case("fi", "file:"));
        let context = upload_context(Some("/w"), "/d", "/h", Some(BrowserUploadPermissionMode::Auto));
        assert_eq!(context.workspace_root.as_deref(), Some("/w"));
        assert_eq!(context.permission_mode, Some(BrowserUploadPermissionMode::Auto));
    }
}

pub fn browser_automation_size(value: &Value) -> usize {
    json_size(value)
}

pub fn size(value: &Value) -> usize {
    json_size(value)
}

pub fn browser_automation_generation(browser_id: &str, lookup: &dyn Fn(&str) -> Option<u64>) -> Option<u64> {
    lookup(browser_id)
}

pub fn browser_automation_state(browser_id: &str, lookup: &dyn Fn(&str) -> Value) -> Value {
    lookup(browser_id)
}

pub fn live_host(available: bool) -> bool {
    available
}

pub fn history_navigation(action: &str, outcome: HistoryNavigationOutcome) -> Result<(), BrowserAutomationError> {
    let _ = action;
    if let Some(err) = history_navigation_error(outcome) {
        return Err(err);
    }
    Ok(())
}

pub fn updated_tab(tabs: &[BrowserTabSnapshot], tab_id: &str) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    tabs.iter()
        .find(|t| t.tabId == tab_id)
        .cloned()
        .ok_or_else(|| BrowserAutomationError::new(BrowserErrorCode::TabNotFound, format!("Browser tab \"{tab_id}\" does not exist.")))
}

pub fn require_page_tab(tabs: &[BrowserTabSnapshot], tab_id: &str, is_local: bool) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    let tab = updated_tab(tabs, tab_id)?;
    if is_local {
        return Err(BrowserAutomationError::new(BrowserErrorCode::LocalFilePage, "Local file pages are not accessible."));
    }
    Ok(tab)
}

pub fn require_controlled_tab(tabs: &[BrowserTabSnapshot], tab_id: &str, is_local: bool, picking: bool) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    let tab = require_page_tab(tabs, tab_id, is_local)?;
    if picking {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "The user is selecting a browser annotation. Retry after selection finishes."));
    }
    if !tab.active {
        return Err(BrowserAutomationError::new(BrowserErrorCode::TabNotActive, "Select this tab for control with browser.activate_tab first."));
    }
    Ok(tab)
}

pub fn require_readable_page_tab(tabs: &[BrowserTabSnapshot], tab_id: &str, is_local: bool, picking: bool, url: &str) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    let tab = require_page_tab(tabs, tab_id, is_local)?;
    if picking {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "The user is selecting a browser annotation. Retry after selection finishes."));
    }
    if url.is_empty() {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "Browser tab has no loaded page."));
    }
    Ok(tab)
}

pub fn require_active_page_tab(tabs: &[BrowserTabSnapshot], tab_id: &str, is_local: bool, picking: bool, url: &str) -> Result<BrowserTabSnapshot, BrowserAutomationError> {
    let tab = require_controlled_tab(tabs, tab_id, is_local, picking)?;
    if url.is_empty() {
        return Err(BrowserAutomationError::new(BrowserErrorCode::PageNotReady, "Browser tab has no loaded page."));
    }
    Ok(tab)
}

pub fn validate_input_control(tab: &BrowserTabSnapshot, current: &BrowserTabSnapshot, expected_lease: Option<&str>, current_lease: Option<&str>) -> Result<(), BrowserAutomationError> {
    if current.browserId != tab.browserId || current_lease != expected_lease {
        return Err(BrowserAutomationError::new(BrowserErrorCode::TabNotActive, "Browser control changed; request a new operation under the current control."));
    }
    Ok(())
}

pub fn validate_navigation_control(tab: &BrowserTabSnapshot, current: &BrowserTabSnapshot, expected_lease: Option<&str>, current_lease: Option<&str>) -> Result<(), BrowserAutomationError> {
    validate_input_control(tab, current, expected_lease, current_lease)
}

pub fn browser_takeover_refusal(taken_over: bool, operation: &str) -> Option<BrowserRunResult> {
    if !taken_over {
        return None;
    }
    Some(BrowserRunResult {
        ok: false,
        operation: operation.to_string(),
        fields: BrowserRunFields {
            error: Some(BrowserRunError {
                code: BrowserErrorCode::WaitingForUser,
                message: "The user has taken over control of the browser.".to_string(),
                lastObserved: None,
            }),
            ..Default::default()
        },
    })
}

pub fn respond_page_dialog(kind: &str, accept: bool, has_text: bool, has_files: bool, multiple: bool, file_count: usize) -> Result<&'static str, BrowserAutomationError> {
    if kind == "upload" {
        return Err(BrowserAutomationError::new(BrowserErrorCode::WaitingForUser, "Only the user can approve an upload."));
    }
    if has_text && kind != "prompt" {
        return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "text only applies to prompt dialogs."));
    }
    if kind == "file" && accept {
        if !has_files {
            return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "files is required to accept a file dialog."));
        }
        if !multiple && file_count > 1 {
            return Err(BrowserAutomationError::new(BrowserErrorCode::InvalidRequest, "This file input accepts one file; send a single path in files."));
        }
    }
    Ok(if accept || kind == "alert" { "accepted" } else { "dismissed" })
}
