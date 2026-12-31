//! Port of `apps/desktop/src/backend/browser/browser-agent-service.ts` (214 lines).
//!
//! Ported as real logic over injectable hosts:
//! - `blockedHostBrowserGuidance` (plus `legacyRejectedResult` and the
//!   `afterExecute` hook body) over the host-browser contract;
//! - `withDeadline` as an abort race with an injectable timer and wait step;
//! - `environmentTempTarget` over an injectable environment lease;
//! - `AgentHostBrowserService` and its private helpers (`isSubagent`,
//!   `loadsToolsOnDemand`, `syncTool`, `toolTimeoutMs`, `createTool`) over
//!   injectable service traits.
//!
//! Boundaries that stay host traits: the MCP output conversion
//! (`mcpResultToExecutableOutput`) and the opaque attachment-store,
//! telemetry and environment handles it receives.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use serde_json::Value;

use crate::apps::desktop::src::backend::browser::browser_host_contract::{
    HostBrowserMessages, HostBrowserRun, HostBrowserRunRequest, HostBrowserRunResult,
    HostBrowserSubagent, HostBrowserSubagentState, HostBrowserToolDefinition, IHostBrowser,
    ISessionHostBrowserService,
};
use crate::apps::desktop::src::backend::browser::host_client::BrowserAbortSignal;
use crate::apps::desktop::src::main::browser::browser_main_turn::BrowserMainTurns;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-agent-service.ts";
pub const TS_LINES: usize = 214;

pub const TS_FUNCTIONS: &[&str] = &["withDeadline", "blockedHostBrowserGuidance"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("HOST_BROWSER_REMINDER_VARIANT", "const"),
    ("HOST_BROWSER_DIALOGS_REMINDER_VARIANT", "const"),
    ("HOST_BROWSER_DEFAULT_TIMEOUT_MS", "const"),
    ("blockedHostBrowserGuidance", "function"),
    ("AgentHostBrowserService", "class"),
];

pub const HOST_BROWSER_REMINDER_VARIANT: &str = "desktop_browser";
pub const HOST_BROWSER_DIALOGS_REMINDER_VARIANT: &str = "desktop-browser-dialogs";
pub const HOST_BROWSER_DEFAULT_TIMEOUT_MS: f64 = 60_000.0;

/// `MAIN_AGENT_ID` from agent-core-v2.
pub const MAIN_AGENT_ID: &str = "main";
/// `MCP_SECTION`, the config section holding `toolTimeoutMs`.
pub const MCP_SECTION: &str = "mcp";
/// The reason the deadline aborts with.
pub const HOST_BROWSER_TIMEOUT_MESSAGE: &str = "MCP error -32001: Request timed out";
/// `LOCAL_ENVIRONMENT_ID` from agent-core-v2.
pub const LOCAL_ENVIRONMENT_ID: &str = "local";
/// The subdirectory `createTool` reserves for preserved originals.
pub const ORIGINAL_IMAGES_SUBDIR: &str = "original-images";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostBrowserDisclosure {
    pub enabled: bool,
}

/// `McpSection` as far as `toolTimeoutMs` reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpSection {
    pub toolTimeoutMs: Option<f64>,
}

/// `toolTimeoutMs()`: the MCP tool timeout or the browser default.
pub fn tool_timeout_ms(section: Option<&McpSection>) -> f64 {
    section
        .and_then(|section| section.toolTimeoutMs)
        .unwrap_or(HOST_BROWSER_DEFAULT_TIMEOUT_MS)
}

/// `context.toolCall` of a `ToolDidExecuteContext`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallInfo {
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolExecutionOutcome {
    Executed,
    Vetoed,
    PreflightRejected,
    ResolutionFailed,
    Synthetic,
    Aborted,
}

/// `ToolDidExecuteContext`: the fields this file reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolDidExecuteContext {
    pub toolCall: ToolCallInfo,
    pub outcome: Option<ToolExecutionOutcome>,
    pub result: ToolResultInfo,
}

/// `context.result` as far as this file reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolResultInfo {
    pub output: Value,
    pub toolCallId: Option<String>,
}

/// `host: Pick<IHostBrowser, 'tool' | 'messages'>`.
pub struct HostBrowserPick {
    pub tool: HostBrowserToolDefinition,
    pub messages: Rc<dyn HostBrowserMessages>,
}

impl HostBrowserPick {
    pub fn from_host(host: &dyn IHostBrowser) -> Self {
        Self {
            tool: host.tool(),
            messages: host.messages(),
        }
    }
}

impl Default for HostBrowserPick {
    fn default() -> Self {
        Self {
            tool: HostBrowserToolDefinition::default(),
            messages: Rc::new(EmptyHostBrowserMessages),
        }
    }
}

/// Neutral messages: every reminder is empty and the describe methods return
/// the reason unchanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmptyHostBrowserMessages;

impl HostBrowserMessages for EmptyHostBrowserMessages {
    fn enabled_reminder(&self) -> &str {
        ""
    }
    fn direct_reminder(&self) -> &str {
        ""
    }
    fn disabled_reminder(&self) -> &str {
        ""
    }
    fn unavailable_notice(&self) -> &str {
        ""
    }
    fn control_off_guidance(&self) -> &str {
        ""
    }
    fn describe_tool_policy(&self, reason: &str) -> String {
        reason.to_string()
    }
    fn describe_rejected_approval(&self, reason: &str) -> String {
        reason.to_string()
    }
}

/// `blockedHostBrowserGuidance`: the guidance explaining why the host browser
/// tool did not run, or `None` when the result needs no explanation.
pub fn blockedHostBrowserGuidance(
    host: &HostBrowserPick,
    context: &ToolDidExecuteContext,
    allowed: bool,
) -> Option<String> {
    let name = context.toolCall.name.as_str();
    let Value::String(output) = &context.result.output else {
        return None;
    };
    if name != host.tool.name {
        return None;
    }
    if output.contains(host.messages.unavailable_notice()) {
        return None;
    }
    if !allowed && output.starts_with(&format!("Tool \"{name}\" not found")) {
        return Some(host.messages.control_off_guidance().to_string());
    }
    if output.starts_with(&format!("Tool \"{name}\" is disabled by the active tool policy")) {
        return Some(host.messages.describe_tool_policy(&format!(
            "The tool policy of this agent does not allow `{name}`, so the built-in browser is unavailable here."
        )));
    }
    if context.outcome == Some(ToolExecutionOutcome::Vetoed)
        && output.starts_with(&format!(
            "Tool \"{name}\" was not run because the user rejected the approval request."
        ))
    {
        return Some(host.messages.describe_rejected_approval(output));
    }
    None
}

/// `legacyRejectedResult`: a failed `rejected` result carrying `text`.
pub fn legacy_rejected_result(context: &ToolDidExecuteContext, text: &str) -> Value {
    json!({
        "toolCallId": context.result.toolCallId.clone().unwrap_or_default(),
        "content": [{ "type": "text", "text": text }],
        "outcome": {
            "type": "failed",
            "error": {
                "outcome": "failed",
                "type": "rejected",
                "phase": "starting",
                "reason": text,
            },
        },
    })
}

/// The `afterExecute` hook body:
/// `guidance === undefined ? undefined : legacyRejectedResult(context, guidance)`.
pub fn after_execute_guidance(
    host: &HostBrowserPick,
    context: &ToolDidExecuteContext,
    allowed: bool,
) -> Option<Value> {
    let guidance = blockedHostBrowserGuidance(host, context, allowed)?;
    Some(legacy_rejected_result(context, &guidance))
}

/// `signal.reason instanceof Error ? signal.reason.message : String(signal.reason)`.
///
/// `BrowserAbortSignal` carries no reason, so an abort reports the DOM
/// default message; the deadline's own reason is tracked by
/// [`CombinedAbortSignal`].
pub fn abort_reason() -> String {
    abort_reason_default()
}

/// `setTimeout` / `clearTimeout` for the deadline race.
///
/// The methods take `&self` because one scheduler is shared by the service's
/// tool closures; implementations use interior mutability.
pub trait DeadlineTimer {
    /// Schedules `on_timeout` after `delay_ms` and returns a handle.
    fn set_timeout(&self, delay_ms: f64, on_timeout: Arc<dyn Fn()>) -> u64;
    fn clear_timeout(&self, handle: u64);
}

/// Clears the timer on every exit path, mirroring the TS `finally`.
struct TimerGuard<'a> {
    timers: &'a dyn DeadlineTimer,
    handle: Option<u64>,
}

impl Drop for TimerGuard<'_> {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.timers.clear_timeout(handle);
        }
    }
}

/// One step of the deadline race: what the injected wait observed.
pub enum DeadlineStep<T> {
    /// The work finished; its result is discarded when an abort won the race.
    Ran(Result<T, String>),
    /// The wait itself reported that the timer expired.
    TimedOut,
    /// The wait itself reported that the parent signal aborted.
    ParentAborted(String),
}

/// `withDeadline(timeoutMs, parent, run)`.
///
/// The combined signal follows `AbortSignal.any([parent, deadline])`: it
/// aborts with the first source's reason, and the deadline's reason is
/// `MCP error -32001: Request timed out`. `step` is the injected wait; a
/// result it returns after either source aborted is discarded like the
/// losing side of the TS `Promise.race`.
pub fn with_deadline<T>(
    timeout_ms: f64,
    parent: &Arc<BrowserAbortSignal>,
    timers: &dyn DeadlineTimer,
    step: &mut dyn FnMut(&CombinedAbortSignal) -> DeadlineStep<T>,
) -> Result<T, String> {
    let deadline = BrowserAbortSignal::new();
    let combined = CombinedAbortSignal::new([
        (parent.clone(), abort_reason()),
        (deadline.clone(), HOST_BROWSER_TIMEOUT_MESSAGE.to_string()),
    ]);
    let guard = if combined.aborted() {
        None
    } else {
        let on_timeout: Arc<dyn Fn()> = {
            let deadline = deadline.clone();
            Arc::new(move || deadline.abort())
        };
        Some(TimerGuard {
            timers,
            handle: Some(timers.set_timeout(timeout_ms, on_timeout)),
        })
    };
    let outcome = match combined.reason() {
        Some(reason) => Err(reason),
        None => match step(&combined) {
            DeadlineStep::Ran(result) => match combined.reason() {
                Some(reason) => Err(reason),
                None => result,
            },
            DeadlineStep::TimedOut => Err(HOST_BROWSER_TIMEOUT_MESSAGE.to_string()),
            DeadlineStep::ParentAborted(reason) => Err(reason),
        },
    };
    drop(guard);
    outcome
}

/// `AbortSignal.any(signals)`: aborted once any source aborts, keeping the
/// first source's reason.
#[derive(Clone)]
pub struct CombinedAbortSignal {
    inner: Arc<Mutex<CombinedAbortState>>,
}

#[derive(Default)]
struct CombinedAbortState {
    aborted: bool,
    reason: Option<String>,
    listeners: Vec<(u64, Arc<dyn Fn() + Send + Sync>)>,
    next_id: u64,
}

fn abort_combined(state: &Arc<Mutex<CombinedAbortState>>, reason: String) {
    let listeners = {
        let mut state = state.lock().unwrap();
        if state.aborted {
            return;
        }
        state.aborted = true;
        state.reason = Some(reason);
        std::mem::take(&mut state.listeners)
    };
    for (_, listener) in listeners {
        listener();
    }
}

impl CombinedAbortSignal {
    pub fn new(sources: impl IntoIterator<Item = (Arc<BrowserAbortSignal>, String)>) -> Self {
        let combined = Self {
            inner: Arc::new(Mutex::new(CombinedAbortState::default())),
        };
        for (signal, reason) in sources {
            let inner = Arc::downgrade(&combined.inner);
            signal.add_abort_listener(Arc::new(move || {
                if let Some(inner) = inner.upgrade() {
                    abort_combined(&inner, reason.clone());
                }
            }));
        }
        combined
    }

    pub fn aborted(&self) -> bool {
        self.inner.lock().unwrap().aborted
    }

    /// The abort reason, or `None` while not aborted.
    pub fn reason(&self) -> Option<String> {
        let state = self.inner.lock().unwrap();
        if state.aborted {
            Some(
                state
                    .reason
                    .clone()
                    .unwrap_or_else(|| abort_reason_default()),
            )
        } else {
            None
        }
    }

    pub fn add_abort_listener(&self, listener: Arc<dyn Fn() + Send + Sync>) -> Box<dyn Fn()> {
        let id = {
            let mut state = self.inner.lock().unwrap();
            if state.aborted {
                drop(state);
                listener();
                return Box::new(|| {});
            }
            let id = state.next_id;
            state.next_id += 1;
            state.listeners.push((id, listener));
            id
        };
        let inner = self.inner.clone();
        Box::new(move || {
            let mut state = inner.lock().unwrap();
            if let Some(index) = state.listeners.iter().position(|(item, _)| *item == id) {
                state.listeners.remove(index);
            }
        })
    }

    /// A `BrowserAbortSignal` that aborts when this signal aborts, so the
    /// host request receives the deadline as well as the parent.
    pub fn derived_signal(&self) -> Arc<BrowserAbortSignal> {
        let signal = BrowserAbortSignal::new();
        if self.aborted() {
            signal.abort();
            return signal;
        }
        let derived = signal.clone();
        let _ = self.add_abort_listener(Arc::new(move || derived.abort()));
        signal
    }
}

fn abort_reason_default() -> String {
    "This operation was aborted".to_string()
}

/// `isSubagent()`: a sub agent that is not a `btw` side chat.
pub fn is_subagent(scope: &ScopeInfo) -> bool {
    scope.agentId != MAIN_AGENT_ID
        && scope.meta.as_ref().and_then(|meta| meta.r#type.as_deref()) == Some("sub")
        && scope
            .meta
            .as_ref()
            .and_then(|meta| meta.labels.get("btw"))
            .map(String::as_str)
            != Some("true")
}

/// `loadsToolsOnDemand()`: the tool-select flag, `true` when the lookup fails.
pub fn loads_tools_on_demand(tool_select_enabled: Result<bool, String>) -> bool {
    tool_select_enabled.unwrap_or(true)
}

/// `syncTool(host)`: register the browser tool only while the session is
/// available and neither registered nor resolved yet.
pub fn sync_tool(
    available: bool,
    registration: &mut Option<Box<dyn Fn()>>,
    resolved: bool,
    register: impl FnOnce() -> Box<dyn Fn()>,
) {
    if !available {
        let taken = registration.take();
        if let Some(dispose) = taken {
            dispose();
        }
        return;
    }
    if registration.is_some() || resolved {
        return;
    }
    *registration = Some(register());
}

/// `loop.snapshot()` fields the subagent state uses.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoopSnapshot {
    pub state: String,
    pub activeTurnId: Option<u64>,
}

/// The blocked state the `attachSubagent` state closure returns from its
/// `catch` branch.
pub fn blocked_subagent_state() -> HostBrowserSubagentState {
    HostBrowserSubagentState {
        running: false,
        turn_id: None,
        profile: None,
        eligible: false,
    }
}

/// The `attachSubagent` state closure: running from the loop snapshot,
/// profile and eligibility from the profile service. Any lookup failure
/// returns the blocked state, matching the TS `try`/`catch`.
pub fn subagent_state(
    snapshot: impl FnOnce() -> Result<LoopSnapshot, String>,
    profile: impl FnOnce() -> Result<String, String>,
) -> HostBrowserSubagentState {
    let Ok(snapshot) = snapshot() else {
        return blocked_subagent_state();
    };
    let Ok(profile) = profile() else {
        return blocked_subagent_state();
    };
    HostBrowserSubagentState {
        running: snapshot.state == "running",
        turn_id: snapshot.activeTurnId,
        eligible: profile != "explore",
        profile: Some(profile),
    }
}

/// `IAgentScopeContext` fields this service reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScopeInfo {
    pub agentId: String,
    pub meta: Option<AgentMeta>,
    pub agentContext: AgentContextInfo,
}

/// `AgentMeta` from session metadata.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentMeta {
    pub r#type: Option<String>,
    pub labels: BTreeMap<String, String>,
}

/// `AgentContext { agentId, generation }` (the space is not read here).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentContextInfo {
    pub agentId: String,
    pub generation: u64,
}

/// `ContextInjectionContext<D>` fields the reminder providers read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextInjectionContext<D> {
    pub lastInjection: Option<Value>,
    pub lastDisclosure: Option<D>,
    pub isNewTurn: bool,
}

/// `ContextInjectionResult<D>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextInjectionResult<D> {
    pub content: String,
    pub disclosure: Option<D>,
}

pub type HostBrowserReminderProvider = Rc<
    dyn Fn(
        &ContextInjectionContext<HostBrowserDisclosure>,
    ) -> Option<ContextInjectionResult<HostBrowserDisclosure>>,
>;
pub type DialogReminderProvider =
    Rc<dyn Fn(&ContextInjectionContext<Value>) -> Option<ContextInjectionResult<Value>>>;

/// The availability reminder: re-emits only when the last injection exists
/// and the disclosed enablement is unchanged.
pub fn host_browser_reminder(
    context: &ContextInjectionContext<HostBrowserDisclosure>,
    enabled: bool,
    loadsToolsOnDemand: bool,
    messages: &dyn HostBrowserMessages,
) -> Option<ContextInjectionResult<HostBrowserDisclosure>> {
    if context.lastInjection.is_some()
        && context
            .lastDisclosure
            .as_ref()
            .map(|disclosure| disclosure.enabled)
            == Some(enabled)
    {
        return None;
    }
    let enabledReminder = if loadsToolsOnDemand {
        messages.enabled_reminder()
    } else {
        messages.direct_reminder()
    };
    Some(ContextInjectionResult {
        content: if enabled {
            enabledReminder.to_string()
        } else {
            messages.disabled_reminder().to_string()
        },
        disclosure: Some(HostBrowserDisclosure { enabled }),
    })
}

/// The dialogs reminder, registered for the main agent only: new turns ask the
/// host, other injections return nothing.
pub fn host_browser_dialog_reminder(
    context: &ContextInjectionContext<Value>,
    dialogReminder: impl FnOnce() -> Option<String>,
) -> Option<ContextInjectionResult<Value>> {
    if !context.isNewTurn {
        return None;
    }
    dialogReminder().map(|content| ContextInjectionResult {
        content,
        disclosure: None,
    })
}

/// `IAgentProfileService.data()` as far as this file reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileData {
    pub profileName: String,
}

/// `EnvironmentTempTarget` from agent-core-v2.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvironmentTempTarget {
    /// The environment filesystem capability object, when present.
    pub fs: Value,
    /// The environment path capability object, when present.
    pub path: Value,
    pub dir: String,
}

/// One acquired environment lease.
pub trait EnvironmentLeaseLike {
    fn environmentId(&self) -> String;
    fn hostTempDir(&self) -> Option<String>;
    /// The `environment.fs` object, `None` when undefined.
    fn fs(&self) -> Option<Value>;
    /// The `environment.path` object, `None` when undefined.
    fn path(&self) -> Option<Value>;
    /// `environment.path.join(base, ...segments)`.
    fn join(&self, base: &str, segments: &[&str]) -> String;
    fn dispose(&self);
}

/// `IAgentEnvironmentService.acquire`.
pub trait IAgentEnvironmentServiceLike {
    fn acquire(&self) -> Result<Box<dyn EnvironmentLeaseLike>, String>;
}

/// `environmentTempTarget(service, subdir, localTempDir?)`.
///
/// The lease is disposed on every path after acquisition; a failed
/// `acquire` returns `None`.
pub fn environment_temp_target(
    service: &dyn IAgentEnvironmentServiceLike,
    subdir: &str,
    local_temp_dir: Option<&str>,
) -> Option<EnvironmentTempTarget> {
    let lease = service.acquire().ok()?;
    let environment_id = lease.environmentId();
    let host_temp_dir = lease.hostTempDir();
    let fs = lease.fs();
    let path = lease.path();
    let temp_dir = host_temp_dir.or_else(|| {
        if environment_id == LOCAL_ENVIRONMENT_ID {
            local_temp_dir.map(str::to_string)
        } else {
            None
        }
    });
    let target = match (fs, path, temp_dir) {
        (Some(fs), Some(path), Some(temp_dir)) => Some(EnvironmentTempTarget {
            fs,
            path,
            dir: lease.join(&temp_dir, &["kimi-code", subdir]),
        }),
        _ => None,
    };
    lease.dispose();
    target
}

/// `ToolRegistrationOptions`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToolRegistrationOptions {
    pub source: Option<&'static str>,
    pub disclosure: Option<&'static str>,
}

/// `{ source: 'mcp', disclosure: 'deferred' }`.
pub const HOST_BROWSER_TOOL_REGISTRATION_OPTIONS: ToolRegistrationOptions =
    ToolRegistrationOptions {
        source: Some("mcp"),
        disclosure: Some("deferred"),
    };

/// `McpOutputOptions` for `mcpResultToExecutableOutput`.
#[derive(Clone)]
pub struct McpOutputOptions {
    pub signal: Arc<BrowserAbortSignal>,
    /// `ISessionMediaStore`, an opaque host handle.
    pub attachmentStore: Option<Value>,
    pub originals: Option<EnvironmentTempTarget>,
    /// `ITelemetryService`, an opaque host handle.
    pub telemetry: Option<Value>,
    pub providerType: Option<String>,
    pub maxImageEdgePx: f64,
}

/// Boundary for `mcpResultToExecutableOutput`; the agent-core conversion has
/// no Rust twin, so the host supplies it.
pub trait McpOutputConverter {
    fn convert(
        &self,
        result: &HostBrowserRunResult,
        qualifiedToolName: &str,
        options: &McpOutputOptions,
    ) -> Result<Value, String>;
}

/// The executable tool `createTool` returns.
#[derive(Clone)]
pub struct HostBrowserExecutableTool {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Map<String, Value>,
    pub approvalRule: String,
    pub execute: Rc<dyn Fn(&Value, &BrowserToolExecuteContext) -> Result<Value, String>>,
}

/// The context `execute` receives (`context.signal`, `context.turnId`).
#[derive(Clone)]
pub struct BrowserToolExecuteContext {
    pub signal: Arc<BrowserAbortSignal>,
    pub turnId: u64,
}

/// The executor hook installed by the constructor.
pub type AfterExecuteHook = Rc<dyn Fn(&ToolDidExecuteContext) -> Option<Value>>;

#[derive(Clone)]
pub struct ToolDecisionContext {
    pub toolName: String,
    pub toolCallId: Option<String>,
    pub args: Value,
    pub turnId: u64,
    pub signal: Arc<BrowserAbortSignal>,
}

pub type StartingHook = Rc<dyn Fn(&ToolDecisionContext) -> Option<Value>>;

pub trait IAgentReminderServiceLike {
    fn register(
        &self,
        variant: &str,
        provider: HostBrowserReminderProvider,
    ) -> Box<dyn Fn()>;
    /// The dialogs reminder has `D = unknown`, so it is a separate method:
    /// trait methods cannot be generic and object safe at once.
    fn registerDialog(&self, variant: &str, provider: DialogReminderProvider)
        -> Box<dyn Fn()>;
}

pub trait IAgentToolExecutorServiceLike {
    fn registerHook(&self, hook: AfterExecuteHook) -> Box<dyn Fn()>;
    fn registerStartingHook(&self, _hook: StartingHook) -> Box<dyn Fn()> {
        Box::new(|| {})
    }
}

pub trait IAgentToolRegistryServiceLike {
    fn reserve(&self, name: &str) -> Box<dyn Fn()>;
    fn resolve(&self, name: &str) -> Option<HostBrowserExecutableTool>;
    fn register(
        &self,
        tool: HostBrowserExecutableTool,
        options: ToolRegistrationOptions,
    ) -> Box<dyn Fn()>;
}

pub trait IAgentLoopServiceLike {
    fn snapshot(&self) -> LoopSnapshot;
    fn getModelProviderType(&self) -> Option<String>;
}

pub trait IInstantiationServiceLike {
    fn toolSelectEnabled(&self) -> Result<bool, String>;
    fn profileData(&self) -> Result<ProfileData, String>;
}

/// `CoreLoopEvent` payload as far as the subagent subscription reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreLoopEnvelope {
    pub agentId: String,
    pub eventType: String,
    pub turnId: u64,
}

pub trait IEventBusLike {
    fn subscribeCoreLoopEvent(
        &self,
        listener: Rc<dyn Fn(&CoreLoopEnvelope)>,
    ) -> Box<dyn Fn()>;
}

pub trait IConfigServiceLike {
    fn getMcpSection(&self) -> Option<McpSection>;
}

pub trait IImageLimitsServiceLike {
    fn maxEdgePx(&self) -> f64;
}

/// The subagent handle `host.attachSubagent` receives.
pub struct AttachedSubagent {
    pub agentId: String,
    pub generation: u64,
    pub state: Box<dyn Fn() -> HostBrowserSubagentState>,
}

impl HostBrowserSubagent for AttachedSubagent {
    fn agent_id(&self) -> &str {
        &self.agentId
    }

    fn generation(&self) -> u64 {
        self.generation
    }

    fn state(&self) -> HostBrowserSubagentState {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.state)()))
            .unwrap_or_else(|_| blocked_subagent_state())
    }
}

/// Everything `AgentHostBrowserService` is constructed with.
pub struct AgentHostBrowserDeps {
    pub sessionId: String,
    pub scope: ScopeInfo,
    pub session: Rc<dyn ISessionHostBrowserService>,
    pub reminders: Rc<dyn IAgentReminderServiceLike>,
    pub registry: Rc<dyn IAgentToolRegistryServiceLike>,
    pub executor: Rc<dyn IAgentToolExecutorServiceLike>,
    pub loopService: Rc<dyn IAgentLoopServiceLike>,
    pub instantiation: Rc<dyn IInstantiationServiceLike>,
    pub eventBus: Rc<dyn IEventBusLike>,
    pub config: Rc<dyn IConfigServiceLike>,
    pub imageLimits: Rc<dyn IImageLimitsServiceLike>,
    pub environment: Rc<dyn IAgentEnvironmentServiceLike>,
    pub converter: Rc<dyn McpOutputConverter>,
    pub attachmentStore: Option<Value>,
    pub telemetry: Option<Value>,
    pub timers: Rc<dyn DeadlineTimer>,
}

struct ServiceState {
    sessionId: String,
    scope: ScopeInfo,
    session: Rc<dyn ISessionHostBrowserService>,
    reminders: Rc<dyn IAgentReminderServiceLike>,
    registry: Rc<dyn IAgentToolRegistryServiceLike>,
    executor: Rc<dyn IAgentToolExecutorServiceLike>,
    loopService: Rc<dyn IAgentLoopServiceLike>,
    instantiation: Rc<dyn IInstantiationServiceLike>,
    eventBus: Rc<dyn IEventBusLike>,
    config: Rc<dyn IConfigServiceLike>,
    imageLimits: Rc<dyn IImageLimitsServiceLike>,
    environment: Rc<dyn IAgentEnvironmentServiceLike>,
    converter: Rc<dyn McpOutputConverter>,
    attachmentStore: Option<Value>,
    telemetry: Option<Value>,
    timers: Rc<dyn DeadlineTimer>,
    main_turns: Rc<RefCell<BrowserMainTurns>>,
    registration: RefCell<Option<Box<dyn Fn()>>>,
    disposables: RefCell<Vec<Box<dyn Fn()>>>,
    disposed: Cell<bool>,
}

impl ServiceState {
    fn push(&self, dispose: Box<dyn Fn()>) {
        self.disposables.borrow_mut().push(dispose);
    }

    fn is_subagent(&self) -> bool {
        is_subagent(&self.scope)
    }

    fn loads_tools_on_demand(&self) -> bool {
        loads_tools_on_demand(self.instantiation.toolSelectEnabled())
    }

    fn tool_timeout_ms(&self) -> f64 {
        tool_timeout_ms(self.config.getMcpSection().as_ref())
    }

    fn sync_tool(&self) {
        let host = self.session.host();
        if !self.session.available() {
            let taken = self.registration.borrow_mut().take();
            if let Some(dispose) = taken {
                dispose();
            }
            return;
        }
        if self.registration.borrow().is_some() || self.registry.resolve(&host.tool().name).is_some()
        {
            return;
        }
        let tool = self.create_tool(&host);
        let registered =
            self.registry
                .register(tool, HOST_BROWSER_TOOL_REGISTRATION_OPTIONS);
        *self.registration.borrow_mut() = Some(registered);
    }

    fn create_tool(&self, host: &Rc<dyn IHostBrowser>) -> HostBrowserExecutableTool {
        let definition = host.tool();
        let name = definition.name.clone();
        let sessionId = self.sessionId.clone();
        let subagent = self.is_subagent();
        let agentId = self.scope.agentContext.agentId.clone();
        let generation = self.scope.agentContext.generation;
        let host = host.clone();
        let converter = self.converter.clone();
        let imageLimits = self.imageLimits.clone();
        let environment = self.environment.clone();
        let loopService = self.loopService.clone();
        let config = self.config.clone();
        let timers = self.timers.clone();
        let attachmentStore = self.attachmentStore.clone();
        let telemetry = self.telemetry.clone();
        let main_turns = self.main_turns.clone();
        let is_main_agent = self.scope.agentId == MAIN_AGENT_ID;
        HostBrowserExecutableTool {
            name: name.clone(),
            description: definition.description,
            parameters: definition.parameters,
            approvalRule: name.clone(),
            execute: Rc::new(move |args: &Value, context: &BrowserToolExecuteContext| {
                let imageMaxEdgePx = imageLimits.maxEdgePx();
                let request = HostBrowserRunRequest {
                    session_id: sessionId.clone(),
                    args: args.clone(),
                    main_turn_number: None,
                    run: if subagent {
                        Some(HostBrowserRun {
                            agent_id: agentId.clone(),
                            generation,
                            turn_id: context.turnId,
                        })
                    } else {
                        None
                    },
                    signal: None,
                    image_max_edge_px: imageMaxEdgePx,
                };
                let timeoutMs = tool_timeout_ms(config.getMcpSection().as_ref());
                let result = with_deadline(
                    timeoutMs,
                    &context.signal,
                    &*timers,
                    &mut |combined| {
                        let deadline_signal = combined.derived_signal();
                        let request = if !subagent && is_main_agent {
                            let binding =
                                main_turns.borrow_mut().bind(context.turnId, &deadline_signal);
                            HostBrowserRunRequest {
                                main_turn_number: binding.main_turn_number,
                                signal: Some(binding.signal),
                                ..request.clone()
                            }
                        } else {
                            HostBrowserRunRequest {
                                signal: Some(deadline_signal),
                                ..request.clone()
                            }
                        };
                        DeadlineStep::Ran(host.run(request))
                    },
                )?;
                converter.convert(
                    &result,
                    &name,
                    &McpOutputOptions {
                        signal: context.signal.clone(),
                        attachmentStore: attachmentStore.clone(),
                        originals: environment_temp_target(
                            &*environment,
                            ORIGINAL_IMAGES_SUBDIR,
                            None,
                        ),
                        telemetry: telemetry.clone(),
                        providerType: loopService.getModelProviderType(),
                        maxImageEdgePx: imageMaxEdgePx,
                    },
                )
            }),
        }
    }

    fn dispose(&self) {
        if self.disposed.get() {
            return;
        }
        self.disposed.set(true);
        let disposables: Vec<Box<dyn Fn()>> = self.disposables.borrow_mut().drain(..).collect();
        for dispose in disposables.into_iter().rev() {
            dispose();
        }
    }
}

/// `AgentHostBrowserService`: registers the browser tool, its reminders and
/// the subagent bookkeeping, then keeps them in sync with session availability.
pub struct AgentHostBrowserService {
    state: Rc<ServiceState>,
}

impl AgentHostBrowserService {
    pub fn new(deps: AgentHostBrowserDeps) -> Self {
        let state = Rc::new(ServiceState {
            sessionId: deps.sessionId,
            scope: deps.scope,
            session: deps.session,
            reminders: deps.reminders,
            registry: deps.registry,
            executor: deps.executor,
            loopService: deps.loopService,
            instantiation: deps.instantiation,
            eventBus: deps.eventBus,
            config: deps.config,
            imageLimits: deps.imageLimits,
            environment: deps.environment,
            converter: deps.converter,
            attachmentStore: deps.attachmentStore,
            telemetry: deps.telemetry,
            timers: deps.timers,
            main_turns: Rc::new(RefCell::new(BrowserMainTurns::new())),
            registration: RefCell::new(None),
            disposables: RefCell::new(Vec::new()),
            disposed: Cell::new(false),
        });
        let service = Self { state };
        service.install();
        service
    }

    fn install(&self) {
        let state = self.state.clone();
        let host = state.session.host();
        let tool_name = host.tool().name;
        let reserve = state.registry.reserve(&tool_name);
        state.push(reserve);

        let session = state.session.clone();
        let instantiation = state.instantiation.clone();
        let messages = host.messages();
        let provider: HostBrowserReminderProvider = Rc::new(move |context| {
            let enabled = session.available();
            let loads = loads_tools_on_demand(instantiation.toolSelectEnabled());
            host_browser_reminder(context, enabled, loads, &*messages)
        });
        let registration = state.reminders.register(HOST_BROWSER_REMINDER_VARIANT, provider);
        state.push(registration);

        let weak = Rc::downgrade(&state);
        let starting_hook: StartingHook = Rc::new(move |context| {
            let state = weak.upgrade()?;
            let host = state.session.host();
            if context.toolName != host.tool().name {
                return None;
            }
            let run = if state.is_subagent() {
                Some(HostBrowserRun {
                    agent_id: state.scope.agentContext.agentId.clone(),
                    generation: state.scope.agentContext.generation,
                    turn_id: context.turnId,
                })
            } else {
                None
            };
            let request = HostBrowserRunRequest {
                session_id: state.sessionId.clone(),
                args: context.args.clone(),
                main_turn_number: None,
                run,
                signal: Some(context.signal.clone()),
                image_max_edge_px: state.imageLimits.maxEdgePx(),
            };
            let refusal = host.refuse_before_approval(request).ok().flatten()?;
            let text = refusal
                .content
                .iter()
                .filter_map(|block| {
                    if block.get("type").and_then(Value::as_str) == Some("text") {
                        block.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            let did_ctx = ToolDidExecuteContext {
                toolCall: ToolCallInfo {
                    name: context.toolName.clone(),
                },
                outcome: Some(ToolExecutionOutcome::Vetoed),
                result: ToolResultInfo {
                    output: Value::String(text.clone()),
                    toolCallId: context.toolCallId.clone(),
                },
            };
            Some(legacy_rejected_result(&did_ctx, &text))
        });
        let unregister_starting = state.executor.registerStartingHook(starting_hook);
        state.push(unregister_starting);

        let session = state.session.clone();
        let hook_host = state.session.host();
        let hook: AfterExecuteHook = Rc::new(move |context| {
            let pick = HostBrowserPick::from_host(&*hook_host);
            after_execute_guidance(&pick, context, session.available())
        });
        let unregister = state.executor.registerHook(hook);
        state.push(unregister);

        if state.scope.agentId == MAIN_AGENT_ID {
            let weak = Rc::downgrade(&state);
            let sessionId = state.sessionId.clone();
            let provider: DialogReminderProvider = Rc::new(move |context| {
                let Some(state) = weak.upgrade() else {
                    return None;
                };
                host_browser_dialog_reminder(context, || {
                    state.session.host().dialog_reminder(&sessionId)
                })
            });
            let registration = state
                .reminders
                .registerDialog(HOST_BROWSER_DIALOGS_REMINDER_VARIANT, provider);
            state.push(registration);

            let weak = Rc::downgrade(&state);
            let sessionId = state.sessionId.clone();
            let unsubscribe = state
                .eventBus
                .subscribeCoreLoopEvent(Rc::new(move |envelope| {
                    let Some(state) = weak.upgrade() else {
                        return;
                    };
                    match envelope.eventType.as_str() {
                        "turn.started" | "turn.resumed" | "step.started" => {
                            if !state.main_turns.borrow().is_active(envelope.turnId) {
                                state.main_turns.borrow_mut().start(envelope.turnId);
                                state.session.host().observe_main_turn(&sessionId, envelope.turnId);
                            }
                        }
                        "turn.ended" => {
                            if state.main_turns.borrow().is_active(envelope.turnId) {
                                state.main_turns.borrow_mut().finish(Some(envelope.turnId));
                            }
                        }
                        _ => {}
                    }
                }));
            state.push(unsubscribe);

            let weak = Rc::downgrade(&state);
            state.push(Box::new(move || {
                if let Some(state) = weak.upgrade() {
                    state.main_turns.borrow_mut().finish(None);
                }
            }));
        }

        if state.is_subagent() {
            let agentId = state.scope.agentContext.agentId.clone();
            let generation = state.scope.agentContext.generation;
            let weak = Rc::downgrade(&state);
            let agent: Rc<dyn HostBrowserSubagent> = Rc::new(AttachedSubagent {
                agentId: agentId.clone(),
                generation,
                state: Box::new(move || {
                    let Some(state) = weak.upgrade() else {
                        return blocked_subagent_state();
                    };
                    subagent_state(
                        || Ok(state.loopService.snapshot()),
                        || state.instantiation.profileData().map(|data| data.profileName),
                    )
                }),
            });
            state.session.host().attach_subagent(&state.sessionId, agent);

            let weak = Rc::downgrade(&state);
            let event_agent_id = agentId.clone();
            let sessionId = state.sessionId.clone();
            let unsubscribe = state
                .eventBus
                .subscribeCoreLoopEvent(Rc::new(move |envelope| {
                    if envelope.eventType != "turn.ended" {
                        return;
                    }
                    let Some(state) = weak.upgrade() else {
                        return;
                    };
                    state.session.host().finish_subagent_turn(
                        &sessionId,
                        HostBrowserRun {
                            agent_id: event_agent_id.clone(),
                            generation,
                            turn_id: envelope.turnId,
                        },
                    );
                }));
            state.push(unsubscribe);

            let weak = Rc::downgrade(&state);
            let sessionId = state.sessionId.clone();
            state.push(Box::new(move || {
                let Some(state) = weak.upgrade() else {
                    return;
                };
                state
                    .session
                    .host()
                    .close_subagent(&sessionId, &agentId, generation);
            }));
        }

        let weak = Rc::downgrade(&state);
        let unsubscribe = state.session.on_did_change_availability(Rc::new(move || {
            if let Some(state) = weak.upgrade() {
                state.sync_tool();
            }
        }));
        state.push(unsubscribe);

        let weak = Rc::downgrade(&state);
        state.push(Box::new(move || {
            let Some(state) = weak.upgrade() else {
                return;
            };
            let taken = state.registration.borrow_mut().take();
            if let Some(dispose) = taken {
                dispose();
            }
        }));

        state.sync_tool();
    }

    pub fn is_subagent(&self) -> bool {
        self.state.is_subagent()
    }

    pub fn loads_tools_on_demand(&self) -> bool {
        self.state.loads_tools_on_demand()
    }

    pub fn tool_timeout_ms(&self) -> f64 {
        self.state.tool_timeout_ms()
    }

    pub fn sync_tool(&self) {
        self.state.sync_tool();
    }

    pub fn registration_active(&self) -> bool {
        self.state.registration.borrow().is_some()
    }

    pub fn dispose(&self) {
        self.state.dispose();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeMessages {
        controlOff: String,
        unavailable: String,
    }

    impl Default for FakeMessages {
        fn default() -> Self {
            Self {
                controlOff: "control off guidance".to_string(),
                unavailable: "the built-in browser is unavailable".to_string(),
            }
        }
    }

    impl HostBrowserMessages for FakeMessages {
        fn enabled_reminder(&self) -> &str {
            "enabled reminder"
        }
        fn direct_reminder(&self) -> &str {
            "direct reminder"
        }
        fn disabled_reminder(&self) -> &str {
            "disabled reminder"
        }
        fn unavailable_notice(&self) -> &str {
            &self.unavailable
        }
        fn control_off_guidance(&self) -> &str {
            &self.controlOff
        }
        fn describe_tool_policy(&self, reason: &str) -> String {
            format!("policy: {reason}")
        }
        fn describe_rejected_approval(&self, reason: &str) -> String {
            format!("rejected: {reason}")
        }
    }

    fn host_pick() -> HostBrowserPick {
        HostBrowserPick {
            tool: HostBrowserToolDefinition {
                name: "mcp__desktop_browser__run".to_string(),
                description: "browser".to_string(),
                parameters: serde_json::Map::new(),
            },
            messages: Rc::new(FakeMessages::default()),
        }
    }

    fn tool_context(output: &str, outcome: Option<ToolExecutionOutcome>) -> ToolDidExecuteContext {
        ToolDidExecuteContext {
            toolCall: ToolCallInfo {
                name: "mcp__desktop_browser__run".to_string(),
            },
            outcome,
            result: ToolResultInfo {
                output: Value::String(output.to_string()),
                toolCallId: Some("call-1".to_string()),
            },
        }
    }

    #[core::prelude::v1::test]
    fn guidance_explains_control_off_and_policy_blocks() {
        let host = host_pick();
        assert_eq!(
            blockedHostBrowserGuidance(
                &host,
                &tool_context("Tool \"mcp__desktop_browser__run\" not found", None),
                false
            ),
            Some("control off guidance".to_string())
        );
        assert_eq!(
            blockedHostBrowserGuidance(
                &host,
                &tool_context("Tool \"mcp__desktop_browser__run\" not found", None),
                true
            ),
            None
        );
        let policy = blockedHostBrowserGuidance(
            &host,
            &tool_context(
                "Tool \"mcp__desktop_browser__run\" is disabled by the active tool policy",
                None,
            ),
            true,
        )
        .unwrap();
        assert_eq!(
            policy,
            "policy: The tool policy of this agent does not allow `mcp__desktop_browser__run`, so the built-in browser is unavailable here."
        );
    }

    #[core::prelude::v1::test]
    fn guidance_handles_rejected_approval_and_skips_unavailable() {
        let host = host_pick();
        let rejected = "Tool \"mcp__desktop_browser__run\" was not run because the user rejected the approval request.";
        assert_eq!(
            blockedHostBrowserGuidance(
                &host,
                &tool_context(rejected, Some(ToolExecutionOutcome::Vetoed)),
                true
            ),
            Some(format!("rejected: {rejected}"))
        );
        assert_eq!(
            blockedHostBrowserGuidance(
                &host,
                &tool_context(rejected, Some(ToolExecutionOutcome::Executed)),
                true
            ),
            None
        );
        assert_eq!(
            blockedHostBrowserGuidance(
                &host,
                &tool_context(
                    "Tool \"mcp__desktop_browser__run\" not found; the built-in browser is unavailable",
                    None
                ),
                false
            ),
            None
        );
        assert_eq!(
            blockedHostBrowserGuidance(&host, &tool_context("other output", None), false),
            None
        );

        let mut other_name = tool_context("Tool \"mcp__desktop_browser__run\" not found", None);
        other_name.toolCall.name = "other".to_string();
        assert_eq!(blockedHostBrowserGuidance(&host, &other_name, false), None);

        let mut non_string = tool_context("", None);
        non_string.result.output = json!([{ "type": "text", "text": "x" }]);
        assert_eq!(blockedHostBrowserGuidance(&host, &non_string, false), None);
    }

    #[core::prelude::v1::test]
    fn rejected_result_replaces_content_and_outcome() {
        let context = tool_context("Tool \"mcp__desktop_browser__run\" not found", Some(ToolExecutionOutcome::Vetoed));
        let result = after_execute_guidance(&host_pick(), &context, false).unwrap();
        assert_eq!(result["toolCallId"], "call-1");
        assert_eq!(result["content"][0]["type"], "text");
        assert_eq!(result["content"][0]["text"], "control off guidance");
        assert_eq!(result["outcome"]["type"], "failed");
        assert_eq!(result["outcome"]["error"]["outcome"], "failed");
        assert_eq!(result["outcome"]["error"]["type"], "rejected");
        assert_eq!(result["outcome"]["error"]["phase"], "starting");
        assert_eq!(result["outcome"]["error"]["reason"], "control off guidance");
        assert_eq!(after_execute_guidance(&host_pick(), &context, true), None, "allowed runs give no guidance");

        let mut missing_id = context.clone();
        missing_id.result.toolCallId = None;
        assert_eq!(legacy_rejected_result(&missing_id, "x")["toolCallId"], "");
    }

    #[derive(Default)]
    struct FakeTimers {
        timers: RefCell<Vec<(f64, Arc<dyn Fn()>)>>,
        cleared: RefCell<Vec<u64>>,
        next: Cell<u64>,
    }

    impl FakeTimers {
        fn fire(&self) {
            let callbacks: Vec<Arc<dyn Fn()>> = self
                .timers
                .borrow()
                .iter()
                .map(|(_, callback)| callback.clone())
                .collect();
            for callback in callbacks {
                callback();
            }
        }

        fn delays(&self) -> Vec<f64> {
            self.timers.borrow().iter().map(|(delay, _)| *delay).collect()
        }
    }

    impl DeadlineTimer for FakeTimers {
        fn set_timeout(&self, delay_ms: f64, on_timeout: Arc<dyn Fn()>) -> u64 {
            let handle = self.next.get() + 1;
            self.next.set(handle);
            self.timers.borrow_mut().push((delay_ms, on_timeout));
            handle
        }

        fn clear_timeout(&self, handle: u64) {
            self.cleared.borrow_mut().push(handle);
        }
    }

    #[core::prelude::v1::test]
    fn deadline_returns_the_run_result_and_clears_its_timer() {
        let parent = BrowserAbortSignal::new();
        let timers = FakeTimers::default();
        let result = with_deadline(60_000.0, &parent, &timers, &mut |_combined| {
            DeadlineStep::Ran(Ok::<String, String>("ran".to_string()))
        })
        .unwrap();
        assert_eq!(result, "ran");
        assert_eq!(timers.delays(), vec![60_000.0]);
        assert_eq!(*timers.cleared.borrow(), vec![1]);
    }

    #[core::prelude::v1::test]
    fn deadline_reports_timeout_and_parent_abort() {
        let parent = BrowserAbortSignal::new();
        let timers = FakeTimers::default();
        let error = with_deadline(5.0, &parent, &timers, &mut |_combined| {
            DeadlineStep::<()>::TimedOut
        })
        .unwrap_err();
        assert_eq!(error, HOST_BROWSER_TIMEOUT_MESSAGE);

        let error = with_deadline(5.0, &parent, &timers, &mut |combined| {
            assert!(combined.reason().is_none(), "the parent has not aborted yet");
            DeadlineStep::<()>::ParentAborted(abort_reason())
        })
        .unwrap_err();
        assert_eq!(error, "This operation was aborted");

        parent.abort();
        let timers = FakeTimers::default();
        let error = with_deadline(5.0, &parent, &timers, &mut |_combined| {
            DeadlineStep::Ran(Ok::<(), String>(()))
        })
        .unwrap_err();
        assert_eq!(error, "This operation was aborted");
        assert!(timers.delays().is_empty());
    }

    #[core::prelude::v1::test]
    fn deadline_discards_work_that_finishes_after_either_abort() {
        let parent = BrowserAbortSignal::new();
        let timers = Rc::new(FakeTimers::default());
        let timers_for_step = timers.clone();
        let error = with_deadline(5.0, &parent, timers.as_ref(), &mut |_combined| {
            timers_for_step.fire();
            DeadlineStep::Ran(Ok::<String, String>("late".to_string()))
        })
        .unwrap_err();
        assert_eq!(error, HOST_BROWSER_TIMEOUT_MESSAGE);

        let parent = BrowserAbortSignal::new();
        let timers = FakeTimers::default();
        let parent_for_step = parent.clone();
        let error = with_deadline(5.0, &parent, &timers, &mut |_combined| {
            parent_for_step.abort();
            DeadlineStep::Ran(Ok::<String, String>("late".to_string()))
        })
        .unwrap_err();
        assert_eq!(error, "This operation was aborted");
    }

    #[core::prelude::v1::test]
    fn combined_signal_keeps_the_first_reason_and_notifies_once() {
        let first = BrowserAbortSignal::new();
        let second = BrowserAbortSignal::new();
        let combined = CombinedAbortSignal::new([
            (first.clone(), "first".to_string()),
            (second.clone(), "second".to_string()),
        ]);
        let fired = Arc::new(Mutex::new(0));
        let flag = fired.clone();
        let unsubscribe = combined.add_abort_listener(Arc::new(move || *flag.lock().unwrap() += 1));
        assert_eq!(combined.reason(), None);
        second.abort();
        assert_eq!(combined.reason().as_deref(), Some("second"));
        first.abort();
        assert_eq!(combined.reason().as_deref(), Some("second"));
        assert_eq!(*fired.lock().unwrap(), 1);
        unsubscribe();

        let already = CombinedAbortSignal::new([(first.clone(), "first".to_string())]);
        assert_eq!(already.reason().as_deref(), Some("first"));
        let late = Arc::new(Mutex::new(false));
        let late_flag = late.clone();
        let _ = already.add_abort_listener(Arc::new(move || *late_flag.lock().unwrap() = true));
        assert!(*late.lock().unwrap());

        let parent = BrowserAbortSignal::new();
        let combined = CombinedAbortSignal::new([(parent.clone(), "parent".to_string())]);
        let derived = combined.derived_signal();
        assert!(!derived.aborted());
        parent.abort();
        assert!(derived.aborted());
    }

    fn scope(agent_id: &str, kind: Option<&str>, btw: Option<&str>) -> ScopeInfo {
        ScopeInfo {
            agentId: agent_id.to_string(),
            meta: Some(AgentMeta {
                r#type: kind.map(str::to_string),
                labels: btw
                    .map(|value| [("btw".to_string(), value.to_string())].into_iter().collect())
                    .unwrap_or_default(),
            }),
            agentContext: AgentContextInfo {
                agentId: agent_id.to_string(),
                generation: 3,
            },
        }
    }

    fn main_scope() -> ScopeInfo {
        ScopeInfo {
            agentId: MAIN_AGENT_ID.to_string(),
            ..ScopeInfo::default()
        }
    }

    #[core::prelude::v1::test]
    fn subagent_detection_follows_meta_type_and_btw_label() {
        assert!(is_subagent(&scope("sub-1", Some("sub"), None)));
        assert!(!is_subagent(&scope("sub-1", Some("sub"), Some("true"))));
        assert!(!is_subagent(&scope("sub-1", Some("main"), None)));
        assert!(!is_subagent(&scope("main", Some("sub"), None)));
        assert!(!is_subagent(&ScopeInfo::default()));
        assert!(loads_tools_on_demand(Ok(true)));
        assert!(!loads_tools_on_demand(Ok(false)));
        assert!(loads_tools_on_demand(Err("no service".to_string())));
    }

    #[core::prelude::v1::test]
    fn sync_tool_registers_only_when_available_and_unregistered() {
        let disposed = Rc::new(RefCell::new(Vec::<&str>::new()));
        let mut registration: Option<Box<dyn Fn()>> = None;
        let flag = disposed.clone();
        sync_tool(true, &mut registration, false, move || {
            Box::new(move || flag.borrow_mut().push("first"))
        });
        assert!(registration.is_some());
        assert!(disposed.borrow().is_empty());
        let mut second_called = false;
        sync_tool(true, &mut registration, false, || {
            second_called = true;
            Box::new(|| {})
        });
        assert!(!second_called);
        sync_tool(false, &mut registration, false, || Box::new(|| {}));
        assert!(registration.is_none());
        assert_eq!(&*disposed.borrow(), &["first"]);

        let flag = disposed.clone();
        sync_tool(true, &mut registration, false, move || {
            Box::new(move || flag.borrow_mut().push("second"))
        });
        assert!(registration.is_some());
        let mut resolved_registration: Option<Box<dyn Fn()>> = None;
        sync_tool(true, &mut resolved_registration, true, || Box::new(|| {}));
        assert!(resolved_registration.is_none());
    }

    #[core::prelude::v1::test]
    fn reminder_providers_rearm_only_on_change() {
        let messages = FakeMessages::default();
        let first =
            host_browser_reminder(&ContextInjectionContext::default(), true, true, &messages).unwrap();
        assert_eq!(first.content, "enabled reminder");
        assert_eq!(first.disclosure, Some(HostBrowserDisclosure { enabled: true }));
        let unchanged = ContextInjectionContext {
            lastInjection: Some(json!({})),
            lastDisclosure: Some(HostBrowserDisclosure { enabled: true }),
            isNewTurn: false,
        };
        assert_eq!(host_browser_reminder(&unchanged, true, true, &messages), None);
        let changed = host_browser_reminder(&unchanged, false, false, &messages).unwrap();
        assert_eq!(changed.content, "disabled reminder");
        let direct =
            host_browser_reminder(&ContextInjectionContext::default(), true, false, &messages)
                .unwrap();
        assert_eq!(direct.content, "direct reminder");

        assert_eq!(
            host_browser_dialog_reminder(&ContextInjectionContext::<Value>::default(), || {
                Some("tabs".to_string())
            }),
            None
        );
        let new_turn = ContextInjectionContext::<Value> {
            isNewTurn: true,
            ..Default::default()
        };
        assert_eq!(host_browser_dialog_reminder(&new_turn, || None), None);
        assert_eq!(
            host_browser_dialog_reminder(&new_turn, || Some("tabs".to_string()))
                .unwrap()
                .content,
            "tabs"
        );
    }

    #[core::prelude::v1::test]
    fn subagent_state_maps_snapshot_and_profile() {
        let running = subagent_state(
            || Ok(LoopSnapshot { state: "running".to_string(), activeTurnId: Some(7) }),
            || Ok("work".to_string()),
        );
        assert!(running.running);
        assert_eq!(running.turn_id, Some(7));
        assert_eq!(running.profile.as_deref(), Some("work"));
        assert!(running.eligible);

        let explore = subagent_state(
            || Ok(LoopSnapshot { state: "idle".to_string(), activeTurnId: None }),
            || Ok("explore".to_string()),
        );
        assert!(!explore.running);
        assert!(!explore.eligible);
        assert_eq!(explore.profile.as_deref(), Some("explore"));

        let failed = subagent_state(
            || Err("loop gone".to_string()),
            || panic!("profile must not be read after a snapshot error"),
        );
        assert_eq!(failed, blocked_subagent_state());
        assert_eq!(failed.profile, None);

        let failed = subagent_state(
            || Ok(LoopSnapshot::default()),
            || Err("profile gone".to_string()),
        );
        assert_eq!(failed, blocked_subagent_state());
    }

    #[core::prelude::v1::test]
    fn timeout_values_follow_the_mcp_section() {
        assert_eq!(tool_timeout_ms(None), 60_000.0);
        assert_eq!(
            tool_timeout_ms(Some(&McpSection { toolTimeoutMs: Some(1234.0) })),
            1234.0
        );
        assert_eq!(tool_timeout_ms(Some(&McpSection { toolTimeoutMs: Some(0.0) })), 0.0);
        assert_eq!(tool_timeout_ms(Some(&McpSection::default())), 60_000.0);
    }

    struct FakeLease {
        config: EnvConfig,
        disposed: Rc<Cell<usize>>,
    }

    #[derive(Clone, Default)]
    struct EnvConfig {
        environment_id: String,
        host_temp_dir: Option<String>,
        fs: Option<Value>,
        path: Option<Value>,
        fail: bool,
    }

    impl EnvironmentLeaseLike for FakeLease {
        fn environmentId(&self) -> String {
            self.config.environment_id.clone()
        }
        fn hostTempDir(&self) -> Option<String> {
            self.config.host_temp_dir.clone()
        }
        fn fs(&self) -> Option<Value> {
            self.config.fs.clone()
        }
        fn path(&self) -> Option<Value> {
            self.config.path.clone()
        }
        fn join(&self, base: &str, segments: &[&str]) -> String {
            let mut out = base.trim_end_matches('/').to_string();
            for segment in segments {
                out.push('/');
                out.push_str(segment);
            }
            out
        }
        fn dispose(&self) {
            self.disposed.set(self.disposed.get() + 1);
        }
    }

    struct FakeEnvironment {
        config: EnvConfig,
        disposed: Rc<Cell<usize>>,
    }

    impl Default for FakeEnvironment {
        fn default() -> Self {
            Self {
                config: EnvConfig {
                    environment_id: LOCAL_ENVIRONMENT_ID.to_string(),
                    host_temp_dir: Some("/host-tmp".to_string()),
                    fs: Some(json!({ "kind": "fs" })),
                    path: Some(json!({ "kind": "path" })),
                    fail: false,
                },
                disposed: Rc::new(Cell::new(0)),
            }
        }
    }

    impl IAgentEnvironmentServiceLike for FakeEnvironment {
        fn acquire(&self) -> Result<Box<dyn EnvironmentLeaseLike>, String> {
            if self.config.fail {
                return Err("no environment".to_string());
            }
            Ok(Box::new(FakeLease {
                config: self.config.clone(),
                disposed: self.disposed.clone(),
            }))
        }
    }

    fn local_env(host_temp_dir: Option<&str>, local_temp_dir: Option<&str>) -> (FakeEnvironment, Option<EnvironmentTempTarget>) {
        let environment = FakeEnvironment {
            config: EnvConfig {
                environment_id: LOCAL_ENVIRONMENT_ID.to_string(),
                host_temp_dir: host_temp_dir.map(str::to_string),
                fs: Some(json!({ "kind": "fs" })),
                path: Some(json!({ "kind": "path" })),
                fail: false,
            },
            disposed: Rc::new(Cell::new(0)),
        };
        let target = environment_temp_target(&environment, "original-images", local_temp_dir);
        (environment, target)
    }

    #[core::prelude::v1::test]
    fn environment_temp_target_prefers_host_dir_and_falls_back_locally() {
        let (environment, target) = local_env(Some("/host"), Some("/local"));
        assert_eq!(target.unwrap().dir, "/host/kimi-code/original-images");
        assert_eq!(environment.disposed.get(), 1);

        let (_, target) = local_env(None, Some("/local"));
        assert_eq!(target.unwrap().dir, "/local/kimi-code/original-images");

        let (_, target) = local_env(None, None);
        assert_eq!(target, None);

        let environment = FakeEnvironment {
            config: EnvConfig {
                environment_id: "remote".to_string(),
                host_temp_dir: None,
                fs: Some(json!({})),
                path: Some(json!({})),
                fail: false,
            },
            disposed: Rc::new(Cell::new(0)),
        };
        assert_eq!(environment_temp_target(&environment, "original-images", Some("/local")), None);

        let environment = FakeEnvironment {
            config: EnvConfig {
                environment_id: LOCAL_ENVIRONMENT_ID.to_string(),
                host_temp_dir: Some("/host".to_string()),
                fs: None,
                path: Some(json!({})),
                fail: false,
            },
            disposed: Rc::new(Cell::new(0)),
        };
        assert_eq!(environment_temp_target(&environment, "original-images", None), None);
        assert_eq!(environment.disposed.get(), 1);

        let environment = FakeEnvironment {
            config: EnvConfig { fail: true, ..EnvConfig::default() },
            disposed: Rc::new(Cell::new(0)),
        };
        assert_eq!(environment_temp_target(&environment, "original-images", None), None);
        assert_eq!(environment.disposed.get(), 0);
    }

    #[derive(Clone)]
    struct FakeHost {
        tool: HostBrowserToolDefinition,
        messages: Rc<dyn HostBrowserMessages>,
        runResult: RefCell<Option<Result<HostBrowserRunResult, String>>>,
        runs: RefCell<Vec<HostBrowserRunRequest>>,
        runSignalsAborted: RefCell<Vec<bool>>,
        duringRun: RefCell<Option<Rc<dyn Fn()>>>,
        attached: RefCell<Vec<(String, Rc<dyn HostBrowserSubagent>)>>,
        finished: RefCell<Vec<(String, HostBrowserRun)>>,
        closed: RefCell<Vec<(String, String, u64)>>,
        observed_main_turns: RefCell<Vec<(String, u64)>>,
        dialog: RefCell<Option<String>>,
    }

    impl Default for FakeHost {
        fn default() -> Self {
            Self {
                tool: HostBrowserToolDefinition {
                    name: "mcp__desktop_browser__run".to_string(),
                    description: "browser".to_string(),
                    parameters: serde_json::Map::new(),
                },
                messages: Rc::new(FakeMessages::default()),
                runResult: RefCell::new(None),
                runs: RefCell::new(Vec::new()),
                runSignalsAborted: RefCell::new(Vec::new()),
                duringRun: RefCell::new(None),
                attached: RefCell::new(Vec::new()),
                finished: RefCell::new(Vec::new()),
                closed: RefCell::new(Vec::new()),
                observed_main_turns: RefCell::new(Vec::new()),
                dialog: RefCell::new(None),
            }
        }
    }

    impl IHostBrowser for FakeHost {
        fn tool(&self) -> HostBrowserToolDefinition {
            self.tool.clone()
        }
        fn messages(&self) -> Rc<dyn HostBrowserMessages> {
            self.messages.clone()
        }
        fn on_did_change_availability(&self, _listener: Rc<dyn Fn()>) -> Box<dyn Fn()> {
            Box::new(|| {})
        }
        fn allows(&self, _session_id: &str) -> bool {
            true
        }
        fn keep_session(&self, _session_id: &str) {}
        fn observe_main_turn(&self, session_id: &str, turn_id: u64) {
            self.observed_main_turns
                .borrow_mut()
                .push((session_id.to_string(), turn_id));
        }
        fn run(&self, request: HostBrowserRunRequest) -> Result<HostBrowserRunResult, String> {
            let during = self.duringRun.borrow_mut().take();
            if let Some(during) = during {
                during();
            }
            self.runSignalsAborted.borrow_mut().push(
                request
                    .signal
                    .as_ref()
                    .map(|signal| signal.aborted())
                    .unwrap_or(false),
            );
            self.runs.borrow_mut().push(request);
            self.runResult
                .borrow()
                .clone()
                .unwrap_or(Ok(HostBrowserRunResult::default()))
        }
        fn attach_subagent(&self, session_id: &str, agent: Rc<dyn HostBrowserSubagent>) {
            self.attached
                .borrow_mut()
                .push((session_id.to_string(), agent));
        }
        fn describe_subagent(
            &self,
            _session_id: &str,
            _agent_id: &str,
            _generation: u64,
            _description: Option<&str>,
        ) {
        }
        fn finish_subagent_turn(&self, session_id: &str, run: HostBrowserRun) {
            self.finished
                .borrow_mut()
                .push((session_id.to_string(), run));
        }
        fn close_subagent(&self, session_id: &str, agent_id: &str, generation: u64) {
            self.closed.borrow_mut().push((
                session_id.to_string(),
                agent_id.to_string(),
                generation,
            ));
        }
        fn close_session(&self, _session_id: &str) {}
        fn dialog_reminder(&self, _session_id: &str) -> Option<String> {
            self.dialog.borrow().clone()
        }
    }

    struct FakeSession {
        host: Rc<FakeHost>,
        available: Cell<bool>,
        listeners: RefCell<Vec<Rc<dyn Fn()>>>,
    }

    impl ISessionHostBrowserService for FakeSession {
        fn host(&self) -> Rc<dyn IHostBrowser> {
            self.host.clone()
        }
        fn on_did_change_availability(&self, listener: Rc<dyn Fn()>) -> Box<dyn Fn()> {
            self.listeners.borrow_mut().push(listener);
            Box::new(|| {})
        }
        fn available(&self) -> bool {
            self.available.get()
        }
    }

    #[derive(Default)]
    struct FakeReminders {
        variants: RefCell<Vec<String>>,
        hostProvider: RefCell<Option<HostBrowserReminderProvider>>,
        dialogProvider: RefCell<Option<DialogReminderProvider>>,
    }

    impl IAgentReminderServiceLike for FakeReminders {
        fn register(
            &self,
            variant: &str,
            provider: HostBrowserReminderProvider,
        ) -> Box<dyn Fn()> {
            self.variants.borrow_mut().push(variant.to_string());
            *self.hostProvider.borrow_mut() = Some(provider);
            Box::new(|| {})
        }
        fn registerDialog(
            &self,
            variant: &str,
            provider: DialogReminderProvider,
        ) -> Box<dyn Fn()> {
            self.variants.borrow_mut().push(variant.to_string());
            *self.dialogProvider.borrow_mut() = Some(provider);
            Box::new(|| {})
        }
    }

    #[derive(Default)]
    struct FakeRegistry {
        resolved: Cell<bool>,
        reserved: RefCell<Vec<String>>,
        registered: RefCell<Vec<HostBrowserExecutableTool>>,
        options: RefCell<Vec<ToolRegistrationOptions>>,
        registrationsDisposed: Rc<Cell<usize>>,
    }

    impl IAgentToolRegistryServiceLike for FakeRegistry {
        fn reserve(&self, name: &str) -> Box<dyn Fn()> {
            self.reserved.borrow_mut().push(name.to_string());
            Box::new(|| {})
        }
        fn resolve(&self, _name: &str) -> Option<HostBrowserExecutableTool> {
            if self.resolved.get() {
                self.registered.borrow().first().cloned()
            } else {
                None
            }
        }
        fn register(
            &self,
            tool: HostBrowserExecutableTool,
            options: ToolRegistrationOptions,
        ) -> Box<dyn Fn()> {
            self.registered.borrow_mut().push(tool);
            self.options.borrow_mut().push(options);
            let disposed = self.registrationsDisposed.clone();
            Box::new(move || disposed.set(disposed.get() + 1))
        }
    }

    #[derive(Default)]
    struct FakeExecutor {
        hook: RefCell<Option<AfterExecuteHook>>,
    }

    impl IAgentToolExecutorServiceLike for FakeExecutor {
        fn registerHook(&self, hook: AfterExecuteHook) -> Box<dyn Fn()> {
            *self.hook.borrow_mut() = Some(hook);
            Box::new(|| {})
        }
    }

    #[derive(Default)]
    struct FakeLoop {
        snapshot: RefCell<LoopSnapshot>,
        providerType: RefCell<Option<String>>,
    }

    impl IAgentLoopServiceLike for FakeLoop {
        fn snapshot(&self) -> LoopSnapshot {
            self.snapshot.borrow().clone()
        }
        fn getModelProviderType(&self) -> Option<String> {
            self.providerType.borrow().clone()
        }
    }

    struct FakeInstantiation {
        toolSelect: Cell<Option<bool>>,
        profile: RefCell<Option<String>>,
    }

    impl Default for FakeInstantiation {
        fn default() -> Self {
            Self {
                toolSelect: Cell::new(Some(true)),
                profile: RefCell::new(Some("work".to_string())),
            }
        }
    }

    impl IInstantiationServiceLike for FakeInstantiation {
        fn toolSelectEnabled(&self) -> Result<bool, String> {
            self.toolSelect.get().ok_or_else(|| "missing".to_string())
        }
        fn profileData(&self) -> Result<ProfileData, String> {
            self.profile
                .borrow()
                .clone()
                .map(|profileName| ProfileData { profileName })
                .ok_or_else(|| "missing".to_string())
        }
    }

    #[derive(Default)]
    struct FakeEventBus {
        listener: RefCell<Option<Rc<dyn Fn(&CoreLoopEnvelope)>>>,
    }

    impl IEventBusLike for FakeEventBus {
        fn subscribeCoreLoopEvent(
            &self,
            listener: Rc<dyn Fn(&CoreLoopEnvelope)>,
        ) -> Box<dyn Fn()> {
            *self.listener.borrow_mut() = Some(listener);
            Box::new(|| {})
        }
    }

    #[derive(Default)]
    struct FakeConfig {
        section: RefCell<Option<McpSection>>,
    }

    impl IConfigServiceLike for FakeConfig {
        fn getMcpSection(&self) -> Option<McpSection> {
            self.section.borrow().clone()
        }
    }

    struct FakeImageLimits {
        maxEdgePx: Cell<f64>,
    }

    impl IImageLimitsServiceLike for FakeImageLimits {
        fn maxEdgePx(&self) -> f64 {
            self.maxEdgePx.get()
        }
    }

    struct FakeConverter {
        calls: RefCell<Vec<(String, McpOutputOptions)>>,
        result: RefCell<Result<Value, String>>,
    }

    impl Default for FakeConverter {
        fn default() -> Self {
            Self {
                calls: RefCell::new(Vec::new()),
                result: RefCell::new(Ok(Value::Null)),
            }
        }
    }

    impl McpOutputConverter for FakeConverter {
        fn convert(
            &self,
            _result: &HostBrowserRunResult,
            qualifiedToolName: &str,
            options: &McpOutputOptions,
        ) -> Result<Value, String> {
            self.calls
                .borrow_mut()
                .push((qualifiedToolName.to_string(), options.clone()));
            self.result.borrow().clone()
        }
    }

    struct Harness {
        host: Rc<FakeHost>,
        session: Rc<FakeSession>,
        reminders: Rc<FakeReminders>,
        registry: Rc<FakeRegistry>,
        executor: Rc<FakeExecutor>,
        loopService: Rc<FakeLoop>,
        instantiation: Rc<FakeInstantiation>,
        eventBus: Rc<FakeEventBus>,
        converter: Rc<FakeConverter>,
        timers: Rc<FakeTimers>,
        config: Rc<FakeConfig>,
        imageLimits: Rc<FakeImageLimits>,
        environment: Rc<FakeEnvironment>,
        scope: ScopeInfo,
    }

    impl Harness {
        fn new(scope: ScopeInfo) -> Self {
            let host = Rc::new(FakeHost::default());
            let session = Rc::new(FakeSession {
                host: host.clone(),
                available: Cell::new(true),
                listeners: RefCell::new(Vec::new()),
            });
            Self {
                host,
                session,
                reminders: Rc::new(FakeReminders::default()),
                registry: Rc::new(FakeRegistry::default()),
                executor: Rc::new(FakeExecutor::default()),
                loopService: Rc::new(FakeLoop::default()),
                instantiation: Rc::new(FakeInstantiation::default()),
                eventBus: Rc::new(FakeEventBus::default()),
                converter: Rc::new(FakeConverter::default()),
                timers: Rc::new(FakeTimers::default()),
                config: Rc::new(FakeConfig::default()),
                imageLimits: Rc::new(FakeImageLimits { maxEdgePx: Cell::new(1600.0) }),
                environment: Rc::new(FakeEnvironment::default()),
                scope,
            }
        }

        fn build(&self) -> AgentHostBrowserService {
            AgentHostBrowserService::new(AgentHostBrowserDeps {
                sessionId: "s1".to_string(),
                scope: self.scope.clone(),
                session: self.session.clone(),
                reminders: self.reminders.clone(),
                registry: self.registry.clone(),
                executor: self.executor.clone(),
                loopService: self.loopService.clone(),
                instantiation: self.instantiation.clone(),
                eventBus: self.eventBus.clone(),
                config: self.config.clone(),
                imageLimits: self.imageLimits.clone(),
                environment: self.environment.clone(),
                converter: self.converter.clone(),
                attachmentStore: None,
                telemetry: None,
                timers: self.timers.clone(),
            })
        }

        fn fire_availability(&self) {
            let listeners: Vec<Rc<dyn Fn()>> = self.session.listeners.borrow().clone();
            for listener in listeners {
                listener();
            }
        }
    }

    #[core::prelude::v1::test]
    fn service_registers_reminders_hook_and_tool_for_the_main_agent() {
        let harness = Harness::new(main_scope());
        let service = harness.build();
        assert_eq!(
            harness.registry.reserved.borrow().as_slice(),
            ["mcp__desktop_browser__run"]
        );
        assert_eq!(
            *harness.reminders.variants.borrow(),
            ["desktop_browser", "desktop-browser-dialogs"]
        );
        assert!(harness.executor.hook.borrow().is_some());
        assert_eq!(harness.registry.registered.borrow().len(), 1);
        assert_eq!(
            harness.registry.options.borrow()[0],
            HOST_BROWSER_TOOL_REGISTRATION_OPTIONS
        );
        assert!(service.registration_active());

        let provider = harness.reminders.hostProvider.borrow().clone().unwrap();
        let first = provider(&ContextInjectionContext::default()).unwrap();
        assert_eq!(first.content, "enabled reminder");
        let unchanged = ContextInjectionContext {
            lastInjection: Some(json!({})),
            lastDisclosure: first.disclosure.clone(),
            isNewTurn: false,
        };
        assert_eq!(provider(&unchanged), None);

        let dialogs = harness.reminders.dialogProvider.borrow().clone().unwrap();
        assert_eq!(
            dialogs(&ContextInjectionContext {
                isNewTurn: false,
                ..Default::default()
            }),
            None
        );
        *harness.host.dialog.borrow_mut() = Some("tabs".to_string());
        assert_eq!(
            dialogs(&ContextInjectionContext {
                isNewTurn: true,
                ..Default::default()
            })
            .unwrap()
            .content,
            "tabs"
        );

        harness.session.available.set(false);
        harness.fire_availability();
        assert!(!service.registration_active());
        assert_eq!(harness.registry.registrationsDisposed.get(), 1);
        harness.session.available.set(true);
        harness.fire_availability();
        assert!(service.registration_active());
        assert_eq!(harness.registry.registered.borrow().len(), 2);

        let hook = harness.executor.hook.borrow().clone().unwrap();
        let blocked = tool_context("Tool \"mcp__desktop_browser__run\" not found", None);
        harness.session.available.set(false);
        assert!(hook(&blocked).is_some());
        harness.session.available.set(true);
        assert!(hook(&blocked).is_none());

        service.dispose();
        assert_eq!(harness.registry.registrationsDisposed.get(), 2);
    }

    #[core::prelude::v1::test]
    fn subagent_attaches_state_subscribes_turn_end_and_closes_on_dispose() {
        let harness = Harness::new(scope("sub-1", Some("sub"), None));
        *harness.loopService.snapshot.borrow_mut() = LoopSnapshot {
            state: "running".to_string(),
            activeTurnId: Some(7),
        };
        *harness.instantiation.profile.borrow_mut() = Some("work".to_string());
        let service = harness.build();

        let attached = harness.host.attached.borrow();
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].0, "s1");
        let agent = attached[0].1.clone();
        drop(attached);
        assert_eq!(agent.agent_id(), "sub-1");
        assert_eq!(agent.generation(), 3);
        let state = agent.state();
        assert!(state.running);
        assert_eq!(state.turn_id, Some(7));
        assert_eq!(state.profile.as_deref(), Some("work"));
        assert!(state.eligible);
        *harness.instantiation.profile.borrow_mut() = Some("explore".to_string());
        assert!(!agent.state().eligible);
        *harness.instantiation.profile.borrow_mut() = None;
        assert_eq!(agent.state(), blocked_subagent_state());

        let listener = harness.eventBus.listener.borrow().clone().unwrap();
        listener(&CoreLoopEnvelope {
            agentId: "sub-1".to_string(),
            eventType: "turn.started".to_string(),
            turnId: 7,
        });
        assert!(harness.host.finished.borrow().is_empty());
        listener(&CoreLoopEnvelope {
            agentId: "sub-1".to_string(),
            eventType: "turn.ended".to_string(),
            turnId: 7,
        });
        assert_eq!(
            harness.host.finished.borrow().as_slice(),
            [(
                "s1".to_string(),
                HostBrowserRun {
                    agent_id: "sub-1".to_string(),
                    generation: 3,
                    turn_id: 7,
                }
            )]
        );

        service.dispose();
        assert_eq!(
            harness.host.closed.borrow().as_slice(),
            [("s1".to_string(), "sub-1".to_string(), 3)]
        );
    }

    #[core::prelude::v1::test]
    fn executable_tool_runs_the_host_under_the_deadline_and_converts_the_result() {
        let harness = Harness::new(main_scope());
        *harness.config.section.borrow_mut() = Some(McpSection {
            toolTimeoutMs: Some(1234.0),
        });
        harness.imageLimits.maxEdgePx.set(640.0);
        *harness.loopService.providerType.borrow_mut() = Some("openai".to_string());
        *harness.host.runResult.borrow_mut() = Some(Ok(HostBrowserRunResult {
            content: vec![json!({ "type": "text", "text": "done" })],
            is_error: false,
        }));
        *harness.converter.result.borrow_mut() = Ok(json!({ "converted": true }));
        let service = harness.build();

        let tool = harness.registry.registered.borrow()[0].clone();
        assert_eq!(tool.name, "mcp__desktop_browser__run");
        assert_eq!(tool.approvalRule, "mcp__desktop_browser__run");
        let signal = BrowserAbortSignal::new();
        let output = (tool.execute)(
            &json!({ "operation": "read" }),
            &BrowserToolExecuteContext {
                signal: signal.clone(),
                turnId: 5,
            },
        )
        .unwrap();
        assert_eq!(output, json!({ "converted": true }));

        let runs = harness.host.runs.borrow();
        assert_eq!(runs[0].session_id, "s1");
        assert_eq!(runs[0].args, json!({ "operation": "read" }));
        assert_eq!(runs[0].image_max_edge_px, 640.0);
        assert!(runs[0].run.is_none());
        drop(runs);
        let calls = harness.converter.calls.borrow();
        assert_eq!(calls[0].0, "mcp__desktop_browser__run");
        assert_eq!(calls[0].1.providerType.as_deref(), Some("openai"));
        assert_eq!(calls[0].1.maxImageEdgePx, 640.0);
        assert_eq!(
            calls[0].1.originals.as_ref().unwrap().dir,
            "/host-tmp/kimi-code/original-images"
        );
        assert_eq!(harness.timers.delays(), vec![1234.0]);
        assert_eq!(*harness.timers.cleared.borrow(), vec![1]);
        service.dispose();
    }

    #[core::prelude::v1::test]
    fn executable_tool_discards_a_run_that_finishes_after_the_deadline() {
        let harness = Harness::new(main_scope());
        let timers = harness.timers.clone();
        *harness.host.duringRun.borrow_mut() = Some(Rc::new(move || timers.fire()));
        let service = harness.build();
        let tool = harness.registry.registered.borrow()[0].clone();
        let error = (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 1,
            },
        )
        .unwrap_err();
        assert_eq!(error, HOST_BROWSER_TIMEOUT_MESSAGE);
        assert!(harness.converter.calls.borrow().is_empty());
        assert_eq!(*harness.host.runSignalsAborted.borrow(), vec![true]);
        service.dispose();
    }

    #[core::prelude::v1::test]
    fn subagent_tool_requests_carry_the_run_identity() {
        let harness = Harness::new(scope("sub-1", Some("sub"), None));
        let service = harness.build();
        let tool = harness.registry.registered.borrow()[0].clone();
        (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 9,
            },
        )
        .unwrap();
        let runs = harness.host.runs.borrow();
        assert_eq!(
            runs[0].run,
            Some(HostBrowserRun {
                agent_id: "sub-1".to_string(),
                generation: 3,
                turn_id: 9,
            })
        );
        service.dispose();
    }

    #[core::prelude::v1::test]
    fn main_turn_binding_tracks_the_active_turn() {
        let harness = Harness::new(main_scope());
        let service = harness.build();
        let listener = harness.eventBus.listener.borrow().clone().unwrap();
        let tool = harness.registry.registered.borrow()[0].clone();

        // No active turn: the run gets a pre-aborted signal and no turn number.
        (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 5,
            },
        )
        .unwrap();
        {
            let runs = harness.host.runs.borrow();
            assert_eq!(runs[0].main_turn_number, None);
            assert!(runs[0].signal.as_ref().unwrap().aborted());
        }

        listener(&CoreLoopEnvelope {
            agentId: MAIN_AGENT_ID.to_string(),
            eventType: "turn.started".to_string(),
            turnId: 5,
        });
        assert_eq!(
            harness.host.observed_main_turns.borrow().as_slice(),
            [("s1".to_string(), 5)]
        );
        // A repeated start of the same turn does not observe it again.
        listener(&CoreLoopEnvelope {
            agentId: MAIN_AGENT_ID.to_string(),
            eventType: "step.started".to_string(),
            turnId: 5,
        });
        assert_eq!(harness.host.observed_main_turns.borrow().len(), 1);

        (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 5,
            },
        )
        .unwrap();
        let bound_signal = {
            let runs = harness.host.runs.borrow();
            assert_eq!(runs[1].main_turn_number, Some(5));
            let signal = runs[1].signal.as_ref().unwrap().clone();
            assert!(!signal.aborted());
            signal
        };

        listener(&CoreLoopEnvelope {
            agentId: MAIN_AGENT_ID.to_string(),
            eventType: "turn.ended".to_string(),
            turnId: 5,
        });
        assert!(bound_signal.aborted());

        // A run for another turn while turn 5 is gone stays unbound.
        (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 5,
            },
        )
        .unwrap();
        let runs = harness.host.runs.borrow();
        assert_eq!(runs[2].main_turn_number, None);
        assert!(runs[2].signal.as_ref().unwrap().aborted());
        drop(runs);

        listener(&CoreLoopEnvelope {
            agentId: MAIN_AGENT_ID.to_string(),
            eventType: "turn.started".to_string(),
            turnId: 6,
        });
        (tool.execute)(
            &json!({}),
            &BrowserToolExecuteContext {
                signal: BrowserAbortSignal::new(),
                turnId: 6,
            },
        )
        .unwrap();
        let active_signal = {
            let runs = harness.host.runs.borrow();
            assert_eq!(runs[3].main_turn_number, Some(6));
            runs[3].signal.as_ref().unwrap().clone()
        };
        service.dispose();
        assert!(active_signal.aborted());
    }
}
