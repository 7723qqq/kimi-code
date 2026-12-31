//! Port of `apps/desktop/src/backend/browser/browser-host-contract.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::marker::PhantomData;
use std::rc::Rc;

use serde_json::{Map, Value};

use super::host_client::BrowserAbortSignal;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-host-contract.ts";
pub const TS_LINES: usize = 88;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HostBrowserToolDefinition", "interface"),
    ("HostBrowserMessages", "interface"),
    ("HostBrowserRun", "interface"),
    ("HostBrowserSubagentState", "interface"),
    ("HostBrowserSubagent", "interface"),
    ("HostBrowserRunRequest", "interface"),
    ("HostBrowserRunResult", "interface"),
    ("IHostBrowser", "interface"),
    ("ISessionHostBrowserService", "interface"),
    ("IAgentHostBrowserService", "interface"),
];

/// Port of `MCPContentBlock` from agent-core-v2; the full MCP block union is
/// not part of this package, so the wire payload is preserved as JSON.
pub type MCPContentBlock = Value;

/// Mirrors the `IDisposable` base interface.
pub trait IDisposable {
    fn dispose(&self);
}

/// A subscription event surface matching `Event<void>`.
pub trait HostBrowserEvent {
    fn subscribe(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()>;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostBrowserToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Map<String, Value>,
}

pub trait HostBrowserMessages {
    fn enabled_reminder(&self) -> &str;
    fn direct_reminder(&self) -> &str;
    fn disabled_reminder(&self) -> &str;
    fn unavailable_notice(&self) -> &str;
    fn control_off_guidance(&self) -> &str;
    fn describe_tool_policy(&self, reason: &str) -> String;
    fn describe_rejected_approval(&self, reason: &str) -> String;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostBrowserRun {
    pub agent_id: String,
    pub generation: u64,
    pub turn_id: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostBrowserSubagentState {
    pub running: bool,
    pub turn_id: Option<u64>,
    pub profile: Option<String>,
    pub eligible: bool,
}

pub trait HostBrowserSubagent {
    fn agent_id(&self) -> &str;
    fn generation(&self) -> u64;
    fn state(&self) -> HostBrowserSubagentState;
}

#[derive(Clone, Default)]
pub struct HostBrowserRunRequest {
    pub session_id: String,
    pub args: Value,
    pub main_turn_number: Option<u64>,
    pub run: Option<HostBrowserRun>,
    pub signal: Option<std::sync::Arc<BrowserAbortSignal>>,
    pub image_max_edge_px: f64,
}

impl PartialEq for HostBrowserRunRequest {
    fn eq(&self, other: &Self) -> bool {
        self.session_id == other.session_id
            && self.args == other.args
            && self.main_turn_number == other.main_turn_number
            && self.run == other.run
            && self.image_max_edge_px == other.image_max_edge_px
            && match (&self.signal, &other.signal) {
                (None, None) => true,
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                _ => false,
            }
    }
}

impl std::fmt::Debug for HostBrowserRunRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostBrowserRunRequest")
            .field("session_id", &self.session_id)
            .field("args", &self.args)
            .field("main_turn_number", &self.main_turn_number)
            .field("run", &self.run)
            .field(
                "signal",
                &self.signal.as_ref().map(|signal| signal.aborted()),
            )
            .field("image_max_edge_px", &self.image_max_edge_px)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostBrowserRunResult {
    pub content: Vec<MCPContentBlock>,
    pub is_error: bool,
}

/// Host browser contract consumed by session/agent services. The TS
/// `run`/`dialogReminder` promises are represented as synchronous `Result` /
/// `Option` returns, matching the rest of this crate's non-async host layer.
pub trait IHostBrowser {
    fn tool(&self) -> HostBrowserToolDefinition;
    fn messages(&self) -> Rc<dyn HostBrowserMessages>;
    fn on_did_change_availability(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()>;
    fn allows(&self, session_id: &str) -> bool;
    fn keep_session(&self, session_id: &str);
    fn observe_main_turn(&self, session_id: &str, turn_id: u64);
    fn run(&self, request: HostBrowserRunRequest) -> Result<HostBrowserRunResult, String>;
    fn refuse_before_approval(
        &self,
        _request: HostBrowserRunRequest,
    ) -> Result<Option<HostBrowserRunResult>, String> {
        Ok(None)
    }
    fn attach_subagent(&self, session_id: &str, agent: Rc<dyn HostBrowserSubagent>);
    fn describe_subagent(
        &self,
        session_id: &str,
        agent_id: &str,
        generation: u64,
        description: Option<&str>,
    );
    fn finish_subagent_turn(&self, session_id: &str, run: HostBrowserRun);
    fn close_subagent(&self, session_id: &str, agent_id: &str, generation: u64);
    fn close_session(&self, session_id: &str);
    fn dialog_reminder(&self, session_id: &str) -> Option<String>;
}

pub trait ISessionHostBrowserService {
    fn host(&self) -> Rc<dyn IHostBrowser>;
    fn on_did_change_availability(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()>;
    fn available(&self) -> bool;
}

pub trait IAgentHostBrowserService: IDisposable {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ServiceIdentifier<T: ?Sized> {
    pub service_id: &'static str,
    _marker: PhantomData<fn() -> *const T>,
}

impl<T: ?Sized> ServiceIdentifier<T> {
    pub fn new(service_id: &'static str) -> Self {
        Self {
            service_id,
            _marker: PhantomData,
        }
    }
}

pub fn create_decorator<T: ?Sized>(service_id: &'static str) -> ServiceIdentifier<T> {
    ServiceIdentifier::new(service_id)
}

/// TS `createDecorator<IHostBrowser>('hostBrowser')` service identifiers.
pub const HOST_BROWSER_SERVICE_ID: &str = "hostBrowser";
pub const SESSION_HOST_BROWSER_SERVICE_ID: &str = "sessionHostBrowserService";
pub const AGENT_HOST_BROWSER_SERVICE_ID: &str = "agentHostBrowserService";

pub fn host_browser_service_identifier() -> ServiceIdentifier<dyn IHostBrowser> {
    create_decorator(HOST_BROWSER_SERVICE_ID)
}

pub fn session_host_browser_service_identifier(
) -> ServiceIdentifier<dyn ISessionHostBrowserService> {
    create_decorator(SESSION_HOST_BROWSER_SERVICE_ID)
}

pub fn agent_host_browser_service_identifier() -> ServiceIdentifier<dyn IAgentHostBrowserService> {
    create_decorator(AGENT_HOST_BROWSER_SERVICE_ID)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn service_identifiers_are_distinct_and_stable() {
        let ids = [
            HOST_BROWSER_SERVICE_ID,
            SESSION_HOST_BROWSER_SERVICE_ID,
            AGENT_HOST_BROWSER_SERVICE_ID,
        ];
        let unique: std::collections::HashSet<&str> = ids.iter().copied().collect();
        assert_eq!(unique.len(), 3);
        assert_eq!(HOST_BROWSER_SERVICE_ID, "hostBrowser");
        assert_eq!(host_browser_service_identifier().service_id, "hostBrowser");
        assert_eq!(
            session_host_browser_service_identifier().service_id,
            "sessionHostBrowserService"
        );
        assert_eq!(
            agent_host_browser_service_identifier().service_id,
            "agentHostBrowserService"
        );
    }

    #[core::prelude::v1::test]
    fn request_optional_fields_default_and_compare() {
        let signal = BrowserAbortSignal::new();
        let request = HostBrowserRunRequest {
            session_id: "s1".to_string(),
            args: serde_json::json!({"operation": "snapshot"}),
            main_turn_number: None,
            run: Some(HostBrowserRun {
                agent_id: "a1".to_string(),
                generation: 2,
                turn_id: 3,
            }),
            signal: Some(signal.clone()),
            image_max_edge_px: 1600.0,
        };
        assert_eq!(request.clone(), request);
        let other = HostBrowserRunRequest {
            signal: Some(BrowserAbortSignal::new()),
            ..request.clone()
        };
        assert_ne!(request, other);
        let empty = HostBrowserRunRequest::default();
        assert!(empty.run.is_none());
        assert!(empty.signal.is_none());
        assert_eq!(
            HostBrowserSubagentState::default(),
            HostBrowserSubagentState {
                running: false,
                turn_id: None,
                profile: None,
                eligible: false,
            }
        );
    }
}