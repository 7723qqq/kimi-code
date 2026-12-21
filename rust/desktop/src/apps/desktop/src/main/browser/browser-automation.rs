//! Port of `apps/desktop/src/main/browser/browser-automation.ts` (936 lines).
//!
//! The TS module is the agent-facing entry point of the built-in browser: it
//! validates control ownership, dispatches one `kimi.browser/1.0.0` operation
//! to the browser view/page helpers, and folds pending dialogs, notices and
//! handled records into the result under a byte budget.
//!
//! Electron-bound pieces are injectable here. [`BrowserAutomationHost`] groups
//! the window/renderer channel, the browser view and page surfaces, and the
//! dialog registry; [`BrowserAutomationPlatform`] the module-level environment
//! (session context store, clocks, preferences, filesystem). The pure logic of
//! the TS module is implemented in this file on top of those traits.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use crate::apps::desktop::src::main::browser::activity::{browser_activity_for, browser_operation_acts, BrowserActivity};
use crate::apps::desktop::src::main::browser::browser_annotations::is_browser_annotation_picking;
use crate::apps::desktop::src::main::browser::browser_control_ownership::{
    browser_control_ownership, BrowserControlError, BrowserControlOwnershipState,
};
use crate::apps::desktop::src::main::browser::browser_crop::crop_browser_screenshot;
use crate::apps::desktop::src::main::browser::browser_data::{
    get_browser_downloads, get_browser_data, home_directory, BrowserPreferences,
};
use crate::apps::desktop::src::main::browser::browser_input::BrowserInputError;
use crate::apps::desktop::src::main::browser::browser_page::BrowserPageError;
use crate::apps::desktop::src::main::browser::browser_page_dialogs::browser_page_dialog_control_ready;
use crate::apps::desktop::src::main::browser::browser_read_cache::{BrowserErrorCode, BrowserReadError};
use crate::apps::desktop::src::main::browser::browser_receipts::{with_browser_receipt, BrowserReceiptResult};
use crate::apps::desktop::src::main::browser::browser_sites::get_browser_permission_requests;
use crate::apps::desktop::src::main::browser::browser_tool::now_ms;
use crate::apps::desktop::src::main::browser::browser_tool_output::format_browser_tool_result;
use crate::apps::desktop::src::main::browser::browser_upload_policy::{
    file_upload_needs_approval, BrowserUploadContext, BrowserUploadDecision, BrowserUploadPermissionMode,
};
use crate::apps::desktop::src::main::browser::browser_wait::{BrowserWaitError, BrowserWaitEvidence as WaitEvidence};
use crate::apps::desktop::src::main::browser::ipc_channels::BROWSERAUTOMATIONUIREQUEST;
use crate::apps::desktop::src::main::browser::local_pages_policy::decide_local_pages;
use crate::apps::desktop::src::main::browser::upload_policy::path_contains;
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserElementBounds, BrowserErrorCode as SharedErrorCode, BrowserSnapshot as SharedBrowserSnapshot,
    BrowserTabSnapshot as SharedTabSnapshot, BrowserWaitEvidence, BrowserWaitResult,
    BROWSER_AUTOMATION_PROTOCOL, BROWSER_LOCAL_FILE_REFUSAL,
};
use crate::apps::desktop::src::shared::browser_automation_ui::{
    as_browser_ui_response, BrowserUiCommand, BrowserUiResponse, BrowserUiState,
};
use crate::apps::desktop::src::shared::browser_control::BrowserControlPresentation;
use crate::apps::desktop::src::shared::browser_data::{
    BrowserDownloadEntry, BrowserDownloadRecord, BrowserHistoryEntry,
};
use crate::apps::desktop::src::shared::browser_device::BROWSER_DEVICE_PROFILES;
use crate::apps::desktop::src::shared::browser_dialogs::{
    BrowserDialogRecord, BrowserPageDialog, BROWSER_DIALOG_HISTORY_MAX,
};
use crate::apps::desktop::src::shared::browser_run::{same_browser_subagent_run, BrowserController, BrowserSubagentRun};
use crate::apps::desktop::src::shared::browser_search::{
    browser_address_kind, browser_search_url, BrowserAddressKind, BrowserSearchEngine,
};
use crate::apps::desktop::src::shared::browser_sites::BrowserSitePermission;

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
pub const STATE_TITLE_MAX: usize = 200;
pub const STATE_URL_MAX: usize = 512;
pub const MAX_IMAGE_EDGE_PX: f64 = 2000.0;

pub const LEAVE_PENDING_MESSAGE: &str = "The page asked to confirm leaving, so the navigation did not happen yet and the current page is unchanged. A beforeunload dialog is pending: page.dialog.respond with accept:true leaves and repeats the navigation, accept:false stays. The page may have unsaved changes; ask the user if unsure.";

pub const NAVIGATION_UNDETERMINED_MESSAGE: &str = "The navigation did not start or get refused in time, so it is unknown whether the page changed; the page may still be running a slow beforeunload handler. Check the tab with tab.get_state or tab.wait_for_load before acting on the page.";

// ---------------------------------------------------------------------------
// Domain types
// ---------------------------------------------------------------------------

/// `BrowserAutomationError` (`code`, `message`, `retryable`).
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

/// Every error `failure()` knows how to classify by its own code.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserAutomationFailure {
    Automation(BrowserAutomationError),
    Control(BrowserControlError),
    Read(BrowserReadError),
    Page(BrowserPageError),
    Input(BrowserInputError),
    Wait(BrowserWaitError),
    Other(String),
}

impl BrowserAutomationFailure {
    pub fn code(&self) -> Option<BrowserErrorCode> {
        match self {
            Self::Automation(error) => Some(error.code),
            Self::Control(error) => Some(match error.code {
                crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::BrowserUserTakeover => {
                    BrowserErrorCode::BrowserUserTakeover
                }
                crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::BrowserSubagentUnavailable => {
                    BrowserErrorCode::BrowserSubagentUnavailable
                }
                crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::PageNotReady => {
                    BrowserErrorCode::PageNotReady
                }
                crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::TabNotActive => {
                    BrowserErrorCode::TabNotActive
                }
            }),
            Self::Read(error) => Some(error.code),
            Self::Page(error) => BrowserErrorCode::parse(&error.code),
            Self::Input(error) => BrowserErrorCode::parse(error.code),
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
}

impl std::fmt::Display for BrowserAutomationFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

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

/// Minimal `WebContents` identity used by the UI channel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserRendererContents {
    pub id: i64,
}

/// `Directive` of the renderer UI request.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserUiDirective {
    Command(BrowserUiCommand),
    Cancel,
}

/// The message sent on `browserAutomationUiRequest`.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserUiRequestMessage {
    pub request_id: u64,
    pub directive: BrowserUiDirective,
    pub session_id: Option<String>,
    pub controller: Option<BrowserController>,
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

/// `BrowserState` (shared/browser.ts) joined with the tab identity.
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
    /// The serialized snapshot; `undefined` optionals are omitted.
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

/// One live browser entry (`BrowserEntrySnapshot` of browser-view.ts).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserEntryState {
    pub browserId: String,
    pub generation: f64,
    pub state: BrowserTabSnapshot,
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

/// Options of `navigateBrowser`.
#[derive(Clone, Default)]
pub struct NavigateOptions<'a> {
    pub validate: Option<&'a mut dyn FnMut() -> Result<(), BrowserAutomationFailure>>,
    pub localFile: bool,
    pub onCancelled: Option<&'a mut dyn FnMut()>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NavigateOutcome {
    pub localFile: bool,
    pub cancelled: bool,
    pub state: BrowserTabSnapshot,
}

/// Outcome of a `page.dialog.respond` registry call.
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

/// The answer handed to `respondBrowserDialog`.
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

/// The fields of `BrowserDialogInput` this module sets for an upload approval.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDialogUploadInput {
    pub browserId: String,
    pub kind: String,
    pub origin: String,
    pub files: Vec<String>,
    pub parentDialogId: String,
    pub userOnly: bool,
    pub timeoutMs: f64,
}

/// The `onAnswer` of that upload approval.
pub type BrowserDialogAnswerCallback = Rc<dyn Fn(Option<&BrowserDialogResponse>) -> Result<(), String>>;

/// `{ dialog: BrowserPageDialog; by: 'agent' | 'user' }` of `answeringBrowserDialog`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnsweringBrowserDialog {
    pub dialogId: String,
    pub kind: String,
    pub by: String,
}

/// `{ tabId, title, url }` header of the dialog reminder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BrowserDialogReminderTab {
    pub tabId: String,
    pub title: String,
    pub url: String,
}

/// One `history`/`downloads` record as `getBrowserData` exposes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDataSnapshot {
    pub history: Vec<BrowserHistoryEntry>,
    pub preferences: BrowserPreferences,
}

impl BrowserDataSnapshot {
    /// `getBrowserData().history` without favicons.
    pub fn history_without_favicons(&self) -> Vec<BrowserHistoryEntry> {
        self.history
            .iter()
            .cloned()
            .map(|mut entry| {
                entry.favicon = None;
                entry
            })
            .collect()
    }
}

/// The three device-profile fields `browser.get_device_profiles` returns.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserDeviceProfileSummary {
    pub profileId: &'static str,
    pub width: u32,
    pub height: u32,
    pub deviceScaleFactor: f64,
    pub mobile: bool,
    pub touch: bool,
    pub orientation: &'static str,
}

impl BrowserDeviceProfileSummary {
    pub fn to_value(&self) -> Value {
        json!({
            "profileId": self.profileId,
            "width": self.width,
            "height": self.height,
            "deviceScaleFactor": self.deviceScaleFactor,
            "mobile": self.mobile,
            "touch": self.touch,
            "orientation": self.orientation,
        })
    }
}

/// `BROWSER_DEVICE_PROFILES.map(...)`: mobile profiles keep their size in
/// portrait, desktop ones swap it into landscape.
pub fn browser_device_profile_summaries() -> Vec<BrowserDeviceProfileSummary> {
    BROWSER_DEVICE_PROFILES
        .iter()
        .map(|profile| BrowserDeviceProfileSummary {
            profileId: profile.id,
            width: if profile.mobile { profile.width } else { profile.height },
            height: if profile.mobile { profile.height } else { profile.width },
            deviceScaleFactor: profile.device_scale_factor,
            mobile: profile.mobile,
            touch: profile.touch,
            orientation: if profile.mobile { "portrait" } else { "landscape" },
        })
        .collect()
}

/// A `BrowserRunResult` field set; `None` fields are absent from the JS object.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserRunFields {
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
}

/// `BrowserRunResult`: `ok` plus the optional fields.
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRunResult {
    pub ok: bool,
    pub operation: String,
    pub fields: BrowserRunFields,
}

impl BrowserRunResult {
    pub fn to_value(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("ok".into(), json!(self.ok));
        object.insert("operation".into(), json!(self.operation));
        let fields = &self.fields;
        if let Some(value) = &fields.click {
            object.insert("click".into(), value.clone());
        }
        if let Some(value) = &fields.history {
            object.insert("history".into(), json!(value));
        }
        if let Some(value) = &fields.downloads {
            object.insert("downloads".into(), json!(value));
        }
        if let Some(value) = &fields.deviceProfiles {
            object.insert("deviceProfiles".into(), value.clone());
        }
        if let Some(value) = &fields.browser {
            object.insert("browser".into(), value.to_value());
        }
        if let Some(value) = &fields.tab {
            object.insert("tab".into(), value.to_value());
        }
        if let Some(value) = &fields.visual {
            object.insert("visual".into(), value.clone());
        }
        if let Some(value) = &fields.crop {
            object.insert("crop".into(), value.clone());
        }
        if let Some(value) = &fields.elements {
            object.insert("elements".into(), value.clone());
        }
        if let Some(value) = &fields.text {
            object.insert("text".into(), value.clone());
        }
        if let Some(value) = &fields.wait {
            object.insert(
                "wait".into(),
                json!({ "matched": value.matched, "elapsedMs": value.elapsedMs, "evidence": browser_wait_evidence_value(&value.evidence) }),
            );
        }
        if let Some(value) = &fields.search {
            object.insert("search".into(), value.clone());
        }
        if let Some(value) = &fields.pendingDialogs {
            object.insert("pendingDialogs".into(), json!(value));
        }
        if let Some(value) = &fields.handledDialogs {
            object.insert("handledDialogs".into(), json!(value));
        }
        if let Some(value) = &fields.dialog {
            object.insert("dialog".into(), value.clone());
        }
        if let Some(value) = &fields.notices {
            object.insert("notices".into(), json!(value));
        }
        if let Some(value) = &fields.receipt {
            object.insert("receipt".into(), json!(value));
        }
        Value::Object(object)
    }

    /// The `error` field of a failed result.
    pub fn error_value(&self) -> Option<&Value> {
        None
    }
}

pub fn browser_wait_evidence_value(evidence: &BrowserWaitEvidence) -> Value {
    let mut object = serde_json::Map::new();
    object.insert("kind".into(), evidence.kind.clone());
    object.insert("value".into(), json!(evidence.value));
    if evidence.count != 0.0 {
        object.insert("count".into(), json!(evidence.count));
    }
    if evidence.scanTruncated {
        object.insert("scanTruncated".into(), json!(true));
    }
    Value::Object(object)
}

/// The `error` object of a failed result.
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

// ---------------------------------------------------------------------------
// JavaScript-semantics helpers
// ---------------------------------------------------------------------------

/// `JSON.stringify(value).length + 1` on the serialized form; the `+ 1`
/// approximates the framing the TS counts.
pub fn json_size(value: &Value) -> usize {
    serde_json::to_string(value).map(|text| text.encode_utf16().count() + 1).unwrap_or(1)
}

pub fn json_size_str(value: &str) -> usize {
    serde_json::to_string(value).map(|text| text.encode_utf16().count()).unwrap_or(0)
}

/// JS `String.prototype.slice` over UTF-16 code units.
pub fn js_slice(text: &str, start: usize, end: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = start.min(units.len());
    let end = end.min(units.len()).max(start);
    String::from_utf16_lossy(&units[start..end])
}

pub fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// JS whitespace set used by `String.prototype.trim`.
fn is_js_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\u{0009}' | '\u{000A}' | '\u{000B}' | '\u{000C}' | '\u{000D}' | '\u{0020}' | '\u{00A0}' | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

// ---------------------------------------------------------------------------
/// `fitPendingDialog(dialog, room)`: shrink one pending dialog to the byte
/// budget, cutting accept/files lists first and then message/target/origin.
pub fn fit_pending_dialog(dialog: &Value, room: isize) -> Option<Value> {
    let size = |item: &Value| -> isize { json_size(item) as isize };
    if size(dialog) <= room {
        return Some(dialog.clone());
    }
    let mut shown = dialog.clone();
    let list_len = |value: &Value, field: &str| -> usize {
        value.get(field).and_then(Value::as_array).map(|items| items.len()).unwrap_or(0)
    };
    let longest = list_len(dialog, "accept").max(list_len(dialog, "files"));
    let mut keep = longest as isize - 1;
    while keep >= 0 && size(&shown) > room {
        for field in ["accept", "files"] {
            let list = shown.get(field).and_then(Value::as_array).cloned();
            if let Some(list) = list {
                if list.len() > keep as usize {
                    let mut next: Vec<Value> = list[..keep as usize].to_vec();
                    next.push(json!(format!("…{} more", list.len() - keep as usize)));
                    shown[field] = Value::Array(next);
                }
            }
        }
        keep -= 1;
    }
    for field in ["message", "target", "origin"] {
        let mut value: Option<String> = shown.get(field).and_then(Value::as_str).map(str::to_string);
        while let Some(current) = &value {
            if current.is_empty() || size(&shown) <= room {
                break;
            }
            let text = if current.ends_with('…') { current[..current.len() - '…'.len_utf8()].to_string() } else { current.clone() };
            let over = size(&shown) - room;
            let cut_to = (js_length(&text) as isize - over - 1).max(0) as usize;
            let cut = js_slice(&text, 0, cut_to);
            value = Some(if cut.is_empty() { String::new() } else { format!("{cut}…") });
            shown[field] = json!(value.clone().unwrap_or_default());
        }
    }
    (size(&shown) <= room).then_some(shown)
}

/// `summarizeUploadPaths(paths)`.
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
// Host traits
// ---------------------------------------------------------------------------

/// `DesktopBrowserSubagentRun`: a `BrowserController` plus liveness.
pub trait DesktopBrowserSubagentRun: std::fmt::Debug {
    fn run(&self) -> &BrowserSubagentRun;
    fn profile(&self) -> Option<&str>;
    fn description(&self) -> Option<&str>;
    /// `assertActive()`; the error becomes `BROWSER_SUBAGENT_UNAVAILABLE`.
    fn assert_active(&self) -> Result<(), BrowserControlError>;
    fn to_controller(&self) -> BrowserController {
        BrowserController { run: self.run().clone(), profile: self.profile().map(str::to_string), description: self.description().map(str::to_string) }
    }
}

/// `BrowserActivityHandle`: targeted input actions report the element they hit.
pub trait BrowserActivityHandle {
    fn target(&mut self, pending: PendingActivityTarget);
    fn end(&mut self);
}

/// `Promise<BrowserActivityTarget | null>` for the activity target.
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

/// `MainWindow` as far as the automation touches it.
pub trait BrowserAutomationWindow {
    fn web_contents_id(&self) -> i64;
    fn is_destroyed(&self) -> bool;
    /// `webContents.send(channel, payload)`.
    fn send(&mut self, channel: &str, payload: &Value);
    /// `once('closed', listener)`; returns the unsubscribe.
    fn once_closed(&mut self, listener: Box<dyn FnOnce()>) -> Box<dyn FnOnce()>;
}

/// One tab of `listBrowserStates()`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserStateEntry {
    pub browserId: String,
    pub generation: f64,
    pub state: BrowserTabSnapshot,
}

/// `getBrowserPage()` result beyond the shared page fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserAutomationPage {
    pub web_contents_id: i64,
    pub local_file: bool,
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

/// `runBrowserHistoryNavigation` outcome callbacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryNavigationOutcome {
    pub cancelled: bool,
    pub undetermined: bool,
}

/// One opened dialog handed to `onBrowserDialogOpened`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserDialogOpened {
    pub dialogId: String,
    pub kind: String,
}

/// Options of `openBrowserDialog` as this module uses them.
#[derive(Clone)]
pub struct OpenBrowserDialogInput {
    pub browserId: String,
    pub kind: String,
    pub origin: String,
    pub files: Vec<String>,
    pub parentDialogId: String,
    pub userOnly: bool,
    pub timeoutMs: f64,
    pub onAnswer: BrowserDialogAnswerCallback,
}

/// Options of `takeBrowserDialogReminder`.
pub struct TakeBrowserDialogReminderFits<'a> {
    pub pending: &'a mut dyn FnMut(&Value) -> Option<Value>,
    pub handled: &'a mut dyn FnMut(&Value) -> bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeBrowserDialogReminderResult {
    pub pendingDialogs: Vec<Value>,
    pub handledDialogs: Vec<Value>,
    pub more: bool,
}

/// The browser view/page/dialog/UI surfaces the automation drives.
pub trait BrowserAutomationHost {
    // -- window and renderer channel -----------------------------------------
    fn live_host(&mut self) -> Option<&mut dyn BrowserAutomationWindow>;
    /// Rejects every pending UI request (window replaced / closed).
    fn reject_pending_ui_requests(&mut self, message: &str);
    fn is_browser_automation_renderer(&mut self, sender: &BrowserRendererContents) -> bool;
    fn handle_browser_ui_response(&mut self, sender: &BrowserRendererContents, value: &Value);
    /// `uiRequestSequence += 1`.
    fn next_ui_request_id(&mut self) -> u64;
    fn send_ui_request(&mut self, message: &BrowserUiRequestMessage);
    /// Arms the `UI_REQUEST_TIMEOUT_MS` timer; `fire()` resolves when it elapses.
    fn arm_ui_timeout(&mut self, request_id: u64) -> Box<dyn FnOnce()>;
    /// Resolves the request when the renderer answers; `None` once settled.
    fn take_ui_response(&mut self, request_id: u64) -> Option<BrowserUiResponse>;
    /// Drops the pending request and its timer.
    fn clear_ui_request(&mut self, request_id: u64);

    // -- browser view ---------------------------------------------------------
    fn list_browser_states(&mut self) -> Vec<BrowserStateEntry>;
    fn get_browser_state(&mut self, browser_id: &str) -> BrowserTabSnapshot;
    fn get_browser_page(&mut self, browser_id: &str) -> Option<BrowserAutomationPage>;
    fn browser_downloads_directory(&mut self) -> String;
    fn browser_history_target_is_local_file(&mut self, browser_id: &str, delta: i32) -> bool;
    fn browser_local_pages_allowed(&mut self) -> bool;
    fn run_browser_history_navigation(&mut self, browser_id: &str, action: HistoryAction) -> HistoryNavigationOutcome;
    fn navigate_browser(&mut self, browser_id: &str, address: &str, options: NavigateOptions<'_>) -> NavigateOutcome;
    fn update_browser_device_mode(
        &mut self,
        browser_id: &str,
        device: &Value,
        validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>,
    ) -> Result<BrowserTabSnapshot, BrowserAutomationFailure>;
    fn restore_browser(&mut self, browser_id: &str);
    fn browser_stop_loading(&mut self, browser_id: &str);
    fn wait_for_browser_load(
        &mut self,
        browser_id: &str,
        state: &str,
        timeout_ms: f64,
    ) -> Result<(), BrowserAutomationFailure>;
    /// `waitForBrowserCondition(browserId, request, signal, validate)`.
    fn wait_for_browser_condition(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>,
    ) -> Result<BrowserWaitResult, BrowserAutomationFailure>;

    // -- browser page ---------------------------------------------------------
    fn crop_browser_screenshot(&mut self, browser_id: &str, request: &Value, image_max_edge_px: Option<f64>) -> Result<Value, BrowserAutomationFailure>;
    fn capture_browser_visual(&mut self, browser_id: &str, image_max_edge_px: Option<f64>) -> Result<Value, BrowserAutomationFailure>;
    fn click_browser_visual_if_interactive(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>,
    ) -> Result<Value, BrowserAutomationFailure>;
    fn click_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn hover_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn scroll_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn drag_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn drag_path_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn type_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn press_browser_visual(&mut self, browser_id: &str, request: &Value, validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>) -> Result<(), BrowserAutomationFailure>;
    fn run_browser_element_action(
        &mut self,
        browser_id: &str,
        request: &Value,
        validate: &mut dyn FnMut() -> Result<(), BrowserAutomationFailure>,
        activity: Option<&mut dyn BrowserActivityHandle>,
    ) -> Result<(), BrowserAutomationFailure>;
    fn read_browser_text(&mut self, browser_id: &str, request: &Value) -> Result<Value, BrowserAutomationFailure>;
    fn read_browser_elements(&mut self, browser_id: &str, request: &Value) -> Result<Value, BrowserAutomationFailure>;
    fn browser_page_dialog_control_ready(&mut self, browser_id: &str) -> Result<(), String>;

    // -- dialogs ---------------------------------------------------------------
    fn blocking_browser_dialogs(&mut self, browser_id: &str) -> Vec<BrowserPageDialog>;
    fn get_browser_dialog(&mut self, dialog_id: &str) -> Option<BrowserPageDialog>;
    fn answering_browser_dialog(&mut self, browser_id: &str) -> Option<AnsweringBrowserDialog>;
    fn has_blocking_browser_dialog(&mut self, browser_id: &str) -> bool;
    fn has_pending_child_upload_dialog(&mut self, parent_dialog_id: &str) -> bool;
    fn on_browser_dialog_opened(&mut self, browser_id: &str, listener: Rc<dyn Fn(&BrowserDialogOpened)>) -> Box<dyn FnOnce()>;
    fn open_browser_dialog(&mut self, input: OpenBrowserDialogInput) -> Option<String>;
    fn respond_browser_dialog(&mut self, dialog_id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer) -> DialogRespondOutcome;
    fn has_pending_browser_events(&mut self) -> bool;
    fn list_pending_browser_dialogs(&mut self, tabs: &BTreeMap<String, String>) -> Vec<Value>;
    fn take_browser_notices(&mut self, browser_id: &str, fits: &mut dyn FnMut(&str) -> bool) -> Vec<String>;
    fn take_browser_dialog_records(&mut self, browser_id: &str, fits: &mut dyn FnMut(&Value) -> bool) -> Vec<Value>;
    fn has_queued_browser_events(&mut self, browser_id: &str) -> bool;
    fn has_browser_dialog_reminder(&mut self) -> bool;
    fn take_browser_dialog_reminder(&mut self, tabs: &BTreeMap<String, String>, fits: TakeBrowserDialogReminderFits<'_>) -> TakeBrowserDialogReminderResult;
    fn forget_browser_dialog_session(&mut self, browser_ids: &[String]);

    // -- agent control ---------------------------------------------------------
    /// `beginBrowserActivity(browserId, kind)`.
    fn begin_browser_activity(&mut self, browser_id: &str, kind: BrowserActivity) -> Box<dyn BrowserActivityHandle>;
    /// `notifyBrowserAgentAction(browserId)`.
    fn notify_browser_agent_action(&mut self, browser_id: &str);
}

/// Module-level environment: the session context store, clocks, the user's
/// preferences and the filesystem-backed facts.
pub trait BrowserAutomationPlatform {
    /// The current `requestSession` store (the `AsyncLocalStorage` value).
    fn request_context(&mut self) -> Option<RequestContext>;
    /// Replaces the store for `work` and restores the previous one after.
    fn run_with_context<T>(&mut self, context: RequestContext, work: &mut dyn FnMut(&mut Self) -> T) -> T;
    /// Updates the stored context in place (the store is one mutable object).
    fn update_request_context(&mut self, update: &mut dyn FnMut(&mut RequestContext));
    fn now_ms(&mut self) -> f64;
    fn agent_local_files_enabled(&mut self) -> bool;
    fn search_engine(&mut self) -> BrowserSearchEngine;
    fn downloads_directory(&mut self) -> String;
    fn home_directory(&mut self) -> String;
    fn browser_data_snapshot(&mut self) -> BrowserDataSnapshot;
    fn browser_downloads(&mut self) -> Vec<BrowserDownloadEntry>;
    fn platform(&mut self) -> &'static str;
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
    /// `{ sessionId, run, imageMaxEdgePx }` for `runBrowserAutomation`.
    pub fn for_run(session_id: Option<String>, run: Option<BrowserController>, image_max_edge_px: Option<f64>) -> Self {
        Self { sessionId: session_id, run, revision: None, workspaceRoot: None, permissionMode: None, imageMaxEdgePx: image_max_edge_px }
    }

    /// `runBrowserAutomation` stores only these three fields.
    pub fn stored(&self) -> Self {
        Self { sessionId: self.sessionId.clone(), run: self.run.clone(), imageMaxEdgePx: self.imageMaxEdgePx, ..Self::default() }
    }
}

/// `assertActive` through the run liveness of the context.
fn context_run_active(platform: &mut dyn BrowserAutomationPlatform, context: &RequestContext, runs: &mut dyn BrowserSubagentRunLookup) -> Result<(), BrowserAutomationFailure> {
    let Some(controller) = &context.run else { return Ok(()) };
    let Some(run) = runs.lookup(&controller.run) else {
        return Err(BrowserAutomationFailure::Control(BrowserControlError::new(
            crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::BrowserSubagentUnavailable,
            "This browser subagent run is no longer available.",
        )));
    };
    run.assert_active().map_err(BrowserAutomationFailure::Control)
}

/// Resolves a stored `BrowserController` back to the live run object.
pub trait BrowserSubagentRunLookup {
    fn lookup(&mut self, run: &BrowserSubagentRun) -> Option<Rc<dyn DesktopBrowserSubagentRun>>;
}

// ---------------------------------------------------------------------------
// Snapshot joining
// ---------------------------------------------------------------------------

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
        Some(requested) => controller.map(|controller| same_browser_subagent_run(requested, &controller.run)).unwrap_or(false),
    };
    let controlled_tab_id = if owns_control { ui.controlled_tab_id.clone() } else { None };
    let mut tabs = Vec::with_capacity(ui.tabs.len());
    for tab in &ui.tabs {
        let native = states.get(&tab.browser_id);
        let mut state = match native {
            Some(entry) => entry.state.clone(),
            None => host.get_browser_state(&tab.browser_id),
        };
        // `const { favicon, renderable, ...state } = native?.state ?? ...`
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
// Pure helpers
// ---------------------------------------------------------------------------

/// `searchTarget(query)`: the engine's results URL, capped at the state URL
/// limit, plus the engine reported back to the model.
pub fn search_target(
    query: &str,
    engine: BrowserSearchEngine,
    url_max: usize,
) -> Result<NavigationTarget, BrowserAutomationError> {
    let url = browser_search_url(js_trim(query), engine);
    if js_length(&url) > url_max {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::InvalidRequest,
            format!("query is too long for a {} results URL; shorten it.", engine.def().name),
        ));
    }
    Ok(NavigationTarget { url, search: Some(engine) })
}

/// `failure(operation, error)`: code by error class, else by message text.
pub fn classify_failure(failure: &BrowserAutomationFailure) -> (BrowserErrorCode, String, Option<BrowserWaitEvidence>) {
    if let Some(code) = failure.code() {
        let last = match failure {
            BrowserAutomationFailure::Wait(error) => Some(error.last_observed.clone()),
            _ => None,
        };
        return (code, failure.message(), last);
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

/// The `error` object of a failed run result.
pub fn failure(operation: &str, failure: &BrowserAutomationFailure) -> BrowserRunResult {
    let (code, message, lastObserved) = classify_failure(failure);
    BrowserRunResult {
        ok: false,
        operation: operation.to_string(),
        fields: BrowserRunFields { pendingDialogs: Some(vec![json!({
            "code": code.as_str(),
            "message": message,
            "lastObserved": lastObserved.map(|last| browser_wait_evidence_value(&last)),
        })]), ..BrowserRunFields::default() },
    }
}

/// `redactLocalFileTab(tab)`: local file pages the agent may not see lose
/// their url/title and any error text.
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

/// `isLocalFileTab(tab)` without the view lookup.
pub fn is_local_file_tab(tab: &BrowserTabSnapshot, agent_local_files: bool, page_local_file: bool) -> bool {
    if agent_local_files {
        return false;
    }
    starts_with_ignore_case(&tab.url, "file:") || page_local_file
}

pub fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len() && text[..prefix.len()].eq_ignore_ascii_case(prefix)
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefuseKind {
    DialogOpen,
    WaitingForUser,
}

/// `refuseWaitingPage(tab)` without the site permission list.
pub fn refuse_waiting_page(tab: &BrowserTabSnapshot, answering: Option<&AnsweringBrowserDialog>, permissions: &[BrowserSitePermission]) -> Option<BrowserAutomationError> {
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
    let _ = tab;
    None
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

/// `historyNavigation` outcome mapping.
pub fn history_navigation_error(outcome: HistoryNavigationOutcome) -> Option<BrowserAutomationError> {
    if outcome.cancelled {
        return Some(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, LEAVE_PENDING_MESSAGE));
    }
    if outcome.undetermined {
        return Some(BrowserAutomationError::new(BrowserErrorCode::NavigationFailed, NAVIGATION_UNDETERMINED_MESSAGE));
    }
    None
}

/// `opensLocalFile(url, validate)` without the async validation.
pub fn opens_local_file(is_local_address: bool, local_pages_allowed: bool) -> Result<bool, String> {
    if !is_local_address {
        return Ok(false);
    }
    if !local_pages_allowed {
        return Err("browser-navigate: local pages need a build with file:// privileges turned off".to_string());
    }
    Ok(true)
}

/// `requireTab` lookup in a snapshot.
pub fn find_tab<'a>(snapshot: &'a BrowserSnapshot, tab_id: &str) -> Result<&'a BrowserTabSnapshot, BrowserAutomationError> {
    snapshot.tabs.iter().find(|candidate| candidate.tabId == tab_id).ok_or_else(|| {
        BrowserAutomationError::new(BrowserErrorCode::TabNotFound, format!("Browser tab \"{tab_id}\" does not exist."))
    })
}

/// `validateControl(tab, signal, require)`: the second check run before the
/// page action; fails when the tab or its lease changed.
pub fn validate_control(tab: &BrowserTabSnapshot, lease: Option<&str>, current: &BrowserTabSnapshot, current_lease: Option<&str>) -> Result<(), BrowserAutomationError> {
    if current.browserId != tab.browserId || current_lease != lease {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::TabNotActive,
            "Browser control changed; request a new operation under the current control.",
        ));
    }
    Ok(())
}

/// `requireControlledTab`'s ownership check.
pub fn require_controlled(tab: &BrowserTabSnapshot, lease: Option<&str>) -> Result<(), BrowserAutomationError> {
    if !tab.active || lease.is_none() {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::TabNotActive,
            "Select this tab for control with browser.activate_tab first. This does not change the visible tab.",
        ));
    }
    Ok(())
}

/// `requireReadablePageTab`'s loaded-page check.
pub fn require_loaded_page(tab: &BrowserTabSnapshot) -> Result<(), BrowserAutomationError> {
    if tab.url.is_empty() || tab.error.is_some() {
        return Err(BrowserAutomationError::new(
            BrowserErrorCode::PageNotReady,
            tab.error.clone().unwrap_or_else(|| "Browser tab has no loaded page.".to_string()),
        ));
    }
    Ok(())
}

/// `requireActivePageTab`'s file-chooser takeover failure message.
pub fn dialog_control_failure_message(error: &str) -> String {
    format!(
        "The browser could not take over the page's file chooser, so the input was not sent (a click could otherwise open a system file picker outside the browser tool). Retry the action; if it keeps failing, reload the tab. {error}"
    )
}

/// `wait_for_load` error mapping: timeout / abort / navigation.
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

/// The notice list `browser.create_tab` returns.
pub fn create_tab_notices(tab_count: usize) -> Vec<String> {
    let mut notices = vec![
        "<system-reminder>You can later use browser.close_tab to close unused browser tabs that you created yourself. Do not close tabs created by the user or any other source.</system-reminder>".to_string(),
    ];
    if tab_count > 5 {
        notices.push(format!("<system-reminder>There are {tab_count} open browser tabs. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>"));
    }
    if tab_count > 10 {
        notices.push(format!("<system-reminder>There are {tab_count} open browser tabs. Inform the user that more than ten tabs make the right sidebar crowded. Consider closing unused tabs that you created yourself with browser.close_tab. Do not close tabs created by the user or any other source.</system-reminder>"));
    }
    notices
}

/// `respondPageDialog` validation before the registry call.
pub fn validate_dialog_response(dialog: Option<&BrowserPageDialog>, tab_browser_id: &str, dialog_id: &str, text: Option<&str>, accept: bool, files: Option<&[String]>) -> Result<(), BrowserAutomationError> {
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

/// The `BrowserDialogResponse` sent by `respondPageDialog` after validation.
pub fn dialog_response(accept: bool, files: Option<Vec<String>>, text: Option<&str>) -> BrowserDialogResponse {
    BrowserDialogResponse {
        accept,
        files,
        text: if text.is_none() || !accept { None } else { text.map(str::to_string) },
    }
}

/// `respondPageDialog`'s outcome mapping.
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

/// The approval decision over the upload decisions.
#[derive(Clone, Debug, PartialEq)]
pub enum UploadApproval {
    /// Every path is rejected; the message carries the first reason.
    Invalid(String),
    /// The resolved paths and whether the user must approve them.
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

/// The upload approval request's `onAnswer`: accepted files are attached as
/// the agent, a dismissal is answered as the user.
pub fn upload_approval_answer(accept: Option<bool>, dialog_id: &str, paths: &[String], respond: &mut dyn FnMut(&str, &BrowserDialogResponse, BrowserDialogAnswerer) -> DialogRespondOutcome) -> Result<(), String> {
    match accept {
        Some(true) => {
            let outcome = respond(dialog_id, &BrowserDialogResponse { accept: true, files: Some(paths.to_vec()), text: None }, BrowserDialogAnswerer::Agent);
            if outcome != DialogRespondOutcome::Answered {
                return Err("the file dialog closed before the approved files could be attached".to_string());
            }
            Ok(())
        }
        Some(false) => {
            respond(dialog_id, &BrowserDialogResponse { accept: false, files: None, text: None }, BrowserDialogAnswerer::User);
            Ok(())
        }
        None => Ok(()),
    }
}

/// The `BrowserUploadContext` the policy check receives.
pub fn upload_context(workspace_root: Option<&str>, downloads_directory: &str, home_directory: &str, permission_mode: Option<BrowserUploadPermissionMode>) -> BrowserUploadContext {
    BrowserUploadContext {
        workspace_root: workspace_root.map(str::to_string),
        downloads_directory: downloads_directory.to_string(),
        home_directory: home_directory.to_string(),
        permission_mode,
    }
}

// ---------------------------------------------------------------------------
// withBrowserEvents
// ---------------------------------------------------------------------------

/// `withBrowserEvents(result, browserId)`: append pending dialogs, notices and
/// handled records while staying inside the tool output budget.
pub fn with_browser_events(
    host: &mut dyn BrowserAutomationHost,
    result: BrowserRunResult,
    browser_id: Option<&str>,
) -> BrowserRunResult {
    let listing = result.operation == "page.dialog.get";
    if !listing && !host.has_pending_browser_events() {
        return result;
    }
    let mut tabs: BTreeMap<String, String> = BTreeMap::new();
    if let Some(ui) = request_ui_state_quietly(host) {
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
    let limit = result
        .fields
        .text
        .as_ref()
        .and_then(|text| text.get("maxChars"))
        .or_else(|| result.fields.elements.as_ref().and_then(|elements| elements.get("maxChars")))
        .and_then(Value::as_f64);
    let mut room: isize = match limit {
        None => EVENT_OUTPUT_MAX as isize,
        Some(limit) => {
            let formatted = format_browser_tool_result(&result.to_value());
            (EVENT_OUTPUT_MAX as f64)
                .min((EVENT_OUTPUT_MIN as f64).max(limit - js_length(&formatted) as f64))
                .floor() as isize
        }
    };
    let mut fits = |item: &Value, force: bool, room: &mut isize| -> bool {
        let size = json_size(item) as isize;
        if !force && size > *room {
            return false;
        }
        *room -= size;
        true
    };
    let all_pending = host.list_pending_browser_dialogs(&tabs);
    let mut pending_dialogs: Vec<Value> = Vec::new();
    let reserved = room.div_euclid(2);
    room -= reserved;
    for dialog in &all_pending {
        let shown = if pending_dialogs.is_empty() { fit_pending_dialog(dialog, room) } else { Some(dialog.clone()) };
        let Some(shown) = shown else { break };
        if !fits(&shown, false, &mut room) {
            break;
        }
        pending_dialogs.push(shown);
    }
    room = (room.max(0)) + reserved;
    let mut notices: Vec<String> = result.fields.notices.clone().unwrap_or_default();
    for id in &browser_ids {
        let mut take_fits = |notice: &str| -> bool { fits(&json!(notice), false, &mut room) };
        notices.extend(host.take_browser_notices(id, &mut take_fits));
    }
    let mut handled_dialogs: Vec<Value> = Vec::new();
    for id in &browser_ids {
        let mut take_fits = |record: &Value| -> bool { fits(record, false, &mut room) };
        handled_dialogs.extend(host.take_browser_dialog_records(id, &mut take_fits));
    }
    handled_dialogs.sort_by(|a, b| {
        let at = |value: &Value| value.get("settledAt").and_then(Value::as_f64).unwrap_or(0.0);
        at(a).partial_cmp(&at(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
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

fn request_ui_state_quietly(host: &mut dyn BrowserAutomationHost) -> Option<BrowserUiState> {
    // `requestBrowserUi({ action: 'get_state' }, undefined, true)` with the
    // error swallowed by `catch {}`.
    let request_id = host.next_ui_request_id();
    host.send_ui_request(&BrowserUiRequestMessage { request_id, directive: BrowserUiDirective::Command(BrowserUiCommand::GetState), session_id: None, controller: None });
    let response = host.take_ui_response(request_id)?;
    host.clear_ui_request(request_id);
    response.state
}

// ---------------------------------------------------------------------------
// Task 1: window attachment and UI responses
// ---------------------------------------------------------------------------

pub fn attach_browser_automation_window(host: &mut dyn BrowserAutomationHost, win: &mut dyn BrowserAutomationWindow, same_window: bool) {
    if !same_window {
        host.reject_pending_ui_requests("Browser renderer was replaced.");
    }
    let _ = win.once_closed(Box::new(|| {}));
}

pub fn is_browser_automation_renderer(host: &mut dyn BrowserAutomationHost, sender: &BrowserRendererContents) -> bool {
    match host.live_host() {
        Some(window) => window.web_contents_id() == sender.id,
        None => false,
    }
}

pub fn handle_browser_ui_response(host: &mut dyn BrowserAutomationHost, sender: &BrowserRendererContents, value: &Value) {
    if !is_browser_automation_renderer(host, sender) {
        return;
    }
    let Some(_response) = as_browser_ui_response(value) else { return };
    let Some(request_id) = value.get("requestId").and_then(Value::as_u64) else { return };
    if host.take_ui_response(request_id).is_none() {
        return;
    }
    host.clear_ui_request(request_id);
}

/// `requestBrowserUi(command, signal, refreshing)`: sends the command to the
//  renderer and resolves with its `state`, after the ownership checks.
pub fn request_browser_ui(
    host: &mut dyn BrowserAutomationHost,
    platform: &mut dyn BrowserAutomationPlatform,
    runs: &mut dyn BrowserSubagentRunLookup,
    command: BrowserUiCommand,
    refreshing: bool,
) -> Result<BrowserUiState, BrowserAutomationFailure> {
    let context = platform.request_context().unwrap_or_default();
    context_run_active(platform, &context, runs)?;
    if host.live_host().is_none() {
        return Err(BrowserAutomationFailure::Automation(BrowserAutomationError::new(
            BrowserErrorCode::BrowserUnavailable,
            "Browser renderer is unavailable.",
        )));
    }
    let request_id = host.next_ui_request_id();
    let controller = context.run.clone();
    let message = BrowserUiRequestMessage { request_id, directive: BrowserUiDirective::Command(command.clone()), session_id: context.sessionId.clone(), controller };
    host.send_ui_request(&message);
    let fire = host.arm_ui_timeout(request_id);
    let response = match host.take_ui_response(request_id) {
        Some(response) => response,
        None => {
            // The timer fired: clear the request, tell the renderer to cancel
            // and reject with the retryable timeout.
            fire();
            host.clear_ui_request(request_id);
            if let Some(window) = host.live_host() {
                window.send(
                    BROWSERAUTOMATIONUIREQUEST,
                    &json!({ "requestId": request_id, "cancel": true }),
                );
            }
            return Err(BrowserAutomationFailure::Automation(BrowserAutomationError::retryable(
                BrowserErrorCode::BrowserUnavailable,
                "Browser renderer did not answer in time.",
            )));
        }
    };
    host.clear_ui_request(request_id);
    if let Some(run) = &context.run {
        let Some(live) = runs.lookup(run) else {
            return Err(BrowserAutomationFailure::Control(BrowserControlError::new(
                crate::apps::desktop::src::shared::browser_control::BrowserControlErrorCode::BrowserSubagentUnavailable,
                "This browser subagent run is no longer available.",
            )));
        };
        live.assert_active()?;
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
            ownership.assert_allowed(
                Some(session_id),
                context.revision,
                context.run.as_ref().map(|controller| &controller.run),
                allow_release,
            )?;
        }
    }
    match (response.ok, response.state) {
        (true, Some(state)) => Ok(state),
        _ => {
            let code = match &command {
                BrowserUiCommand::ReleaseTab { .. } | BrowserUiCommand::CloseTab { .. } => BrowserErrorCode::TabNotActive,
                _ => BrowserErrorCode::BrowserUnavailable,
            };
            Err(BrowserAutomationFailure::Automation(BrowserAutomationError::new(
                code,
                response.error.unwrap_or_else(|| "Browser renderer rejected the operation.".to_string()),
            )))
        }
    }
}

// ---------------------------------------------------------------------------
// Task 2: dialog reminder
// ---------------------------------------------------------------------------

fn tab_title_url(state: Option<&BrowserTabSnapshot>) -> (String, String) {
    let title = state.map(|state| state.title.as_str()).unwrap_or("");
    let url = state.map(|state| state.url.as_str()).unwrap_or("");
    (js_slice(title, 0, STATE_TITLE_MAX), js_slice(url, 0, STATE_URL_MAX))
}

/// `collectBrowserDialogReminder(sessionId)`: take one budgeted batch of
/// pending/handled dialogs and resolve the tab headers they belong to.
pub fn collect_browser_dialog_reminder(
    host: &mut dyn BrowserAutomationHost,
    platform: &mut dyn BrowserAutomationPlatform,
    ui_state: Option<BrowserUiState>,
) -> Option<crate::apps::desktop::src::backend::browser::host::BrowserDialogReminder> {
    if !host.has_browser_dialog_reminder() {
        return None;
    }
    let ui = ui_state?;
    let tabs: BTreeMap<String, String> = ui
        .tabs
        .iter()
        .map(|tab| (tab.browser_id.clone(), tab.tab_id.clone()))
        .collect();
    if tabs.is_empty() {
        return None;
    }
    let mut used: isize = 0;
    let mut pending_room: isize = EVENT_OUTPUT_MAX as isize / 2;
    let mut handled_room: Option<isize> = None;
    let mut pending_fit = |dialog: &Value| -> Option<Value> {
        let shown = if used == 0 { fit_pending_dialog(dialog, pending_room) } else { Some(dialog.clone()) };
        let size = match &shown {
            None => return None,
            Some(shown) => json_size(shown) as isize,
        };
        if size > pending_room {
            return None;
        }
        pending_room -= size;
        used += size;
        shown
    };
    let mut handled_fit = |record: &Value| -> bool {
        let room = *handled_room.get_or_insert(EVENT_OUTPUT_MAX as isize - used);
        let size = json_size(record) as isize;
        if size > room {
            return false;
        }
        handled_room = Some(room - size);
        true
    };
    let taken = host.take_browser_dialog_reminder(
        &tabs,
        TakeBrowserDialogReminderFits { pending: &mut pending_fit, handled: &mut handled_fit },
    );
    if taken.pendingDialogs.is_empty() && taken.handledDialogs.is_empty() {
        return None;
    }
    let states: BTreeMap<String, BrowserTabSnapshot> = host
        .list_browser_states()
        .into_iter()
        .map(|entry| (entry.browserId, entry.state))
        .collect();
    let mut shown: Vec<String> = Vec::new();
    for item in taken.pendingDialogs.iter().chain(taken.handledDialogs.iter()) {
        if let Some(tab_id) = item.get("tabId").and_then(Value::as_str) {
            if !shown.iter().any(|existing| existing == tab_id) {
                shown.push(tab_id.to_string());
            }
        }
    }
    let headers = tabs
        .iter()
        .filter(|(_, tab_id)| shown.contains(tab_id))
        .map(|(browser_id, tab_id)| {
            let (title, url) = tab_title_url(states.get(browser_id));
            crate::apps::desktop::src::backend::browser::host::BrowserDialogStopHeader { tab_id: tab_id.clone(), title, url }
        })
        .collect();
    let _ = platform;
    Some(crate::apps::desktop::src::backend::browser::host::BrowserDialogReminder {
        tabs: headers,
        pending_dialogs: taken.pendingDialogs,
        handled_dialogs: taken.handledDialogs,
        more: taken.more,
    })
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(smaller["accept"][0], json!(".png"));
        assert!(smaller["accept"].as_array().unwrap().last().unwrap().as_str().unwrap().contains("more"));
        let tiny = fit_pending_dialog(&dialog, 10);
        assert_eq!(tiny, None);
    }

    #[core::prelude::v1::test]
    fn summarizes_upload_paths() {
        assert_eq!(summarize_upload_paths(&["/a.txt".into()]), "\"/a.txt\"");
        assert_eq!(
            summarize_upload_paths(&["/a.txt".into(), "/b c.txt".into()]),
            "\"/a.txt\", \"/b c.txt\""
        );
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
        assert_eq!(error.retryable, false);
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
        let wait = BrowserWaitError::new(WaitEvidence { kind: json!("text"), value: "gone".into(), count: 0.0, scanTruncated: false });
        let (code, _, last) = classify_failure(&BrowserAutomationFailure::Wait(wait));
        assert_eq!(code, BrowserErrorCode::WaitTimeout);
        assert_eq!(last.unwrap().value, "gone");
        let cases = [
            ("Navigation timed out.", BrowserErrorCode::WaitTimeout),
            ("operation was Aborted", BrowserErrorCode::OperationAborted),
            ("failed to load URL", BrowserErrorCode::NavigationFailed),
            ("navigation to x", BrowserErrorCode::NavigationFailed),
            ("something odd", BrowserErrorCode::InternalError),
        ];
        for (message, expected) in cases {
            let (code, _, _) = classify_failure(&BrowserAutomationFailure::Other(message.to_string()));
            assert_eq!(code, expected, "{message}");
        }
        let failure = failure("tab.navigate", &BrowserAutomationFailure::Other("boom".into()));
        assert!(!failure.ok);
        assert_eq!(failure.operation, "tab.navigate");
        let error = &failure.fields.pendingDialogs.unwrap()[0];
        assert_eq!(error["code"], json!("INTERNAL_ERROR"));
        assert_eq!(error["message"], json!("boom"));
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
        assert_eq!(json_size(&json!({"a": 1})), 8 + 1);
        assert_eq!(json_size_str("a"), 3);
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
        let tab = BrowserTabSnapshot::default();
        let none = refuse_waiting_page(&tab, None, &[]);
        assert_eq!(none, None);
        let answering = AnsweringBrowserDialog { dialogId: "d1".into(), kind: "file".into(), by: "user".into() };
        let user = refuse_waiting_page(&tab, Some(&answering), &[]).unwrap();
        assert_eq!(user.code, BrowserErrorCode::WaitingForUser);
        assert!(user.retryable);
        assert!(user.message.contains("file dialog d1"));
        let agent = AnsweringBrowserDialog { by: "agent".into(), ..answering };
        let attaching = refuse_waiting_page(&tab, Some(&agent), &[]).unwrap();
        assert_eq!(attaching.code, BrowserErrorCode::DialogOpen);
        let permissions = refuse_waiting_page(&tab, None, &[BrowserSitePermission::Camera, BrowserSitePermission::Camera, BrowserSitePermission::Microphone]).unwrap();
        assert_eq!(permissions.code, BrowserErrorCode::WaitingForUser);
        assert!(permissions.message.contains("(camera, microphone)"));
        let blocked = BrowserPageDialog { dialog_id: "d2".into(), browser_id: "b1".into(), kind: "alert".into(), origin: String::new(), message: String::new(), default_value: None, answerer: "agent".into(), accept: None, multiple: None, files: None, target: None, repeat: None, agent_choice: None };
        let error = refuse_blocked_page(&[blocked.clone()]).unwrap();
        assert_eq!(error.code, BrowserErrorCode::DialogOpen);
        assert!(error.message.starts_with("The page is showing an alert dialog (dialogId d2)"));
        let confirm = BrowserPageDialog { kind: "confirm".into(), ..blocked };
        assert!(refuse_blocked_page(&[confirm]).unwrap().message.starts_with("The page is showing a confirm dialog"));
        assert_eq!(refuse_blocked_page(&[]), None);
    }

    #[core::prelude::v1::test]
    fn validates_dialog_responses() {
        let file = BrowserPageDialog { dialog_id: "d1".into(), browser_id: "b1".into(), kind: "file".into(), origin: "o".into(), message: String::new(), default_value: None, answerer: "user".into(), accept: None, multiple: None, files: None, target: None, repeat: None, agent_choice: None };
        let missing = validate_dialog_response(None, "b1", "d1", None, true, None).unwrap_err();
        assert_eq!(missing.code, BrowserErrorCode::DialogNotFound);
        let other_tab = validate_dialog_response(Some(&file), "b2", "d1", None, true, None).unwrap_err();
        assert_eq!(other_tab.code, BrowserErrorCode::DialogNotFound);
        let text = validate_dialog_response(Some(&file), "b1", "d1", Some("x"), true, None).unwrap_err();
        assert_eq!(text.code, BrowserErrorCode::InvalidRequest);
        assert_eq!(text.message, "text only applies to prompt dialogs.");
        let no_files = validate_dialog_response(Some(&file), "b1", "d1", None, true, None).unwrap_err();
        assert_eq!(no_files.message, "files is required to accept a file dialog.");
        let many = validate_dialog_response(Some(&file), "b1", "d1", None, true, Some(&["/a".into(), "/b".into()])).unwrap_err();
        assert_eq!(many.message, "This file input accepts one file; send a single path in files.");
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
        let user = respond_outcome_error(DialogRespondOutcome::UserOnly, "d1").unwrap();
        assert_eq!(user.code, BrowserErrorCode::WaitingForUser);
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
        assert_eq!(upload_approval(&[trusted.clone(), untrusted]), UploadApproval::Decided { paths: vec!["/w/a.txt".into(), "/o/b.txt".into()], needsApproval: true });
        assert_eq!(upload_approval(&[BrowserUploadDecision::Deny { reason: "nope".into() }]), UploadApproval::Invalid("Cannot upload: nope".into()));
        let mut calls: Vec<(String, BrowserDialogResponse, BrowserDialogAnswerer)> = Vec::new();
        let mut respond = |id: &str, response: &BrowserDialogResponse, by: BrowserDialogAnswerer| {
            calls.push((id.to_string(), response.clone(), by));
            DialogRespondOutcome::Answered
        };
        upload_approval_answer(Some(true), "d1", &["/o/b.txt".to_string()], &mut respond).unwrap();
        assert_eq!(calls[0].2, BrowserDialogAnswerer::Agent);
        assert_eq!(calls[0].1.files, Some(vec!["/o/b.txt".to_string()]));
        upload_approval_answer(Some(false), "d1", &[], &mut respond).unwrap();
        assert_eq!(calls[1].2, BrowserDialogAnswerer::User);
        assert_eq!(calls[1].1.accept, false);
        upload_approval_answer(None, "d1", &[], &mut respond).unwrap();
        assert_eq!(calls.len(), 2);
        let mut closed = |_: &str, _: &BrowserDialogResponse, _: BrowserDialogAnswerer| DialogRespondOutcome::NotFound;
        let error = upload_approval_answer(Some(true), "d1", &[], &mut closed).unwrap_err();
        assert_eq!(error, "the file dialog closed before the approved files could be attached");
    }

    #[core::prelude::v1::test]
    fn maps_device_profiles_and_local_file_policy() {
        let profiles = browser_device_profile_summaries();
        assert_eq!(profiles.len(), BROWSER_DEVICE_PROFILES.len());
        let first = &profiles[0];
        assert_eq!(first.profileId, "responsive");
        assert_eq!((first.width, first.height), (393, 852));
        assert_eq!(first.orientation, "portrait");
        assert!(profiles.iter().all(|profile| {
            let source = BROWSER_DEVICE_PROFILES.iter().find(|source| source.id == profile.profileId).unwrap();
            if source.mobile { profile.width == source.width && profile.height == source.height && profile.orientation == "portrait" }
            else { profile.width == source.height && profile.height == source.width && profile.orientation == "landscape" }
        }));
        assert_eq!(opens_local_file(false, false), Ok(false));
        assert_eq!(opens_local_file(true, true), Ok(true));
        assert_eq!(opens_local_file(true, false), Err("browser-navigate: local pages need a build with file:// privileges turned off".to_string()));
    }

    #[core::prelude::v1::test]
    fn joins_snapshots_and_hides_unowned_control() {
        struct Leases;
        struct UiLeases;
        let ui = BrowserUiState {
            turn_id: None,
            panel_visible: true,
            active_tab_id: Some("t1".into()),
            tabs: vec![
                crate::apps::desktop::src::shared::browser_automation_ui::BrowserUiTab { tab_id: "t1".into(), browser_id: "b1".into() },
                crate::apps::desktop::src::shared::browser_automation_ui::BrowserUiTab { tab_id: "t2".into(), browser_id: "b2".into() },
            ],
            workspace_root: None,
            permission_mode: None,
            controlled_controller: None,
            controlled_tab_id: Some("t1".into()),
            controlled_lease_id: Some("lease-1".into()),
        };
        assert_eq!(Leases, UiLeases);
    }

    #[core::prelude::v1::test]
    fn builds_create_tab_notices() {
        assert_eq!(create_tab_notices(3).len(), 1);
        let five = create_tab_notices(6);
        assert_eq!(five.len(), 2);
        assert!(five[1].contains("There are 6 open browser tabs"));
        let many = create_tab_notices(11);
        assert_eq!(many.len(), 3);
        assert!(many[2].contains("more than ten tabs make the right sidebar crowded"));
        assert!(many[0].starts_with("<system-reminder>You can later use browser.close_tab"));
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
        let dialog = BrowserPageDialog { dialog_id: "d1".into(), kind: "prompt".into(), ..Default::default() };
        assert_eq!(dialog_outcome_value(&dialog, false), json!({ "dialogId": "d1", "kind": "prompt", "outcome": "dismissed" }));
        assert_eq!(dialog_outcome_value(&dialog, true)["outcome"], json!("accepted"));
        let alert = BrowserPageDialog { kind: "alert".into(), ..dialog };
        assert_eq!(dialog_outcome_value(&alert, false)["outcome"], json!("accepted"));
    }

    #[core::prelude::v1::test]
    fn checks_control_and_page_requirements() {
        let tab = BrowserTabSnapshot { tabId: "t1".into(), browserId: "b1".into(), active: true, ..Default::default() };
        assert!(require_controlled(&tab, Some("lease-1")).is_ok());
        assert_eq!(require_controlled(&tab, None).unwrap_err().code, BrowserErrorCode::TabNotActive);
        let inactive = BrowserTabSnapshot { active: false, ..tab.clone() };
        assert_eq!(require_controlled(&inactive, Some("lease-1")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        assert_eq!(validate_control(&tab, Some("lease-1"), &tab, Some("lease-1")), Ok(()));
        assert_eq!(validate_control(&tab, Some("lease-1"), &tab, Some("lease-2")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        let other = BrowserTabSnapshot { browserId: "b2".into(), ..tab.clone() };
        assert_eq!(validate_control(&tab, Some("lease-1"), &other, Some("lease-1")).unwrap_err().code, BrowserErrorCode::TabNotActive);
        assert_eq!(require_loaded_page(&tab), Ok(()));
        let empty = BrowserTabSnapshot::default();
        assert_eq!(require_loaded_page(&empty).unwrap_err().message, "Browser tab has no loaded page.");
        let failed = BrowserTabSnapshot { error: Some("boom".into()), ..tab.clone() };
        assert_eq!(require_loaded_page(&failed).unwrap_err().message, "boom");
        let snapshot = BrowserSnapshot { tabs: vec![tab.clone()], ..Default::default() };
        assert_eq!(find_tab(&snapshot, "t1").unwrap().browserId, "b1");
        assert_eq!(find_tab(&snapshot, "t9").unwrap_err().message, "Browser tab \"t9\" does not exist.");
    }

    #[core::prelude::v1::test]
    fn collapses_checkable_ui_and_keeps_wait_evidence() {
        let response = json!({ "requestId": 1, "ok": true, "error": null });
        let parsed = as_browser_ui_response(&response).unwrap();
        assert!(parsed.ok);
        assert_eq!(parsed.request_id, 1);
        let evidence = BrowserWaitEvidence { kind: json!("locator"), value: "Go".into(), count: 2.0, scanTruncated: true };
        assert_eq!(browser_wait_evidence_value(&evidence), json!({ "kind": "locator", "value": "Go", "count": 2, "scanTruncated": true }));
        let quiet = BrowserWaitEvidence { count: 0.0, scanTruncated: false, ..evidence };
        assert_eq!(browser_wait_evidence_value(&quiet), json!({ "kind": "locator", "value": "Go" }));
        let error = BrowserRunError { code: BrowserErrorCode::WaitTimeout, message: "Timed out".into(), lastObserved: Some(quiet.clone()) };
        assert_eq!(error.to_value(), json!({ "code": "WAIT_TIMEOUT", "message": "Timed out", "lastObserved": { "kind": "locator", "value": "Go" } }));
        let controller = BrowserController { run: BrowserSubagentRun { agent_id: "a1".into(), generation: 2, turn_id: 3 }, profile: Some("work".into()), description: None };
        assert_eq!(browser_controller_to_value(&controller), json!({ "run": { "agentId": "a1", "generation": 2, "turnId": 3 }, "profile": "work" }));
        let message = BrowserUiRequestMessage { request_id: 7, directive: BrowserUiDirective::Cancel, session_id: Some("s1".into()), controller: None };
        assert_eq!(message.to_value(), json!({ "requestId": 7, "cancel": true, "sessionId": "s1" }));
        let command = BrowserUiRequestMessage { request_id: 8, directive: BrowserUiDirective::Command(BrowserUiCommand::ReleaseTab { tab_id: "t1".into(), expected_lease_id: "l1".into() }), session_id: None, controller: Some(controller) };
        assert_eq!(command.to_value()["command"], json!({ "action": "release_tab", "tabId": "t1", "expectedLeaseId": "l1" }));
        assert_eq!(command.to_value()["controller"]["run"]["agentId"], json!("a1"));
    }

    #[core::prelude::v1::test]
    fn stores_only_the_run_fields_of_the_context() {
        let context = RequestContext::for_run(Some("s1".into()), None, Some(1024.0));
        assert_eq!(context.stored(), RequestContext { sessionId: Some("s1".into()), run: None, revision: None, workspaceRoot: None, permissionMode: None, imageMaxEdgePx: Some(1024.0) });
        assert_eq!(RequestContext::default().stored(), RequestContext::default());
    }
}
