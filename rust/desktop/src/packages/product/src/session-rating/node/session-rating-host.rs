//! Port of `packages/product/src/session-rating/node/session-rating-host.ts` (408 lines).
//!
//! The TS host wires the agent-core session manager to per-session rating
//! mounts. Live core services, the event bus and node fs are isolated behind
//! the [`SessionRatingHostEnvironment`] trait (same pattern as
//! `app-client/src/stores/approvals.rs`); the host keeps the real state
//! machine: mounted-session map, manager subscriptions, mount/unmount,
//! main-agent attach/detach, ready/recovery and preview tracking.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::packages::product::src::client_configs::node::client_configs::{
    ClientConfigClient, ClientConfigEnvironment, ClientConfigFetchOptions as ClientConfigsFetchOptions,
    ClientConfigSchema,
};
use crate::packages::product::src::session_rating::common::survey_popup_config::{
    default_survey_popup_payload, parse_survey_popup_partial, SurveyPopupPayload,
};
use crate::packages::product::src::session_rating::common::types::{RatingOffer, SurveyKind};
use crate::packages::product::src::session_rating::node::cooldown_store::{
    rating_cooldown_file, RatingCooldownStore,
};
use crate::packages::product::src::session_rating::node::engine::{
    mount_session_rating, RatingConfigFeed, RatingEnvironment, ResumedAgentSeed, SessionFact,
    SessionRatingDeps, SessionRatingMountImpl,
};
use crate::packages::product::src::session_rating::node::event_properties::SurveyEventName;
use crate::packages::product::src::session_rating::node::kfc::RatingModelRoute;
use crate::packages::product::src::session_rating::node::ledger::{RatingTracker, SessionRatingLedger};
use crate::packages::product::src::session_rating::node::survey_popup_config_feed::{
    cloud_survey_popup_config_feed, ClientConfigFetchOptions, SurveyPopupConfigClient,
    SurveyPopupConfigFeed, SurveyPopupConfigFeedDeps,
};
use crate::packages::product::src::session_rating::node::survey_turns::{
    is_survey_turn_origin, mount_survey_turn_counter, MountedSurveyTurnCounter, SurveyEventDispatcher,
    SurveyTurnParticipant,
};

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/session-rating-host.ts";
pub const TS_LINES: usize = 408;

pub const TS_FUNCTIONS: &[&str] = &[
    "memoryCooldownStore",
    "LazyConfigFeed.readyForEvaluation",
    "LazyConfigFeed.payload",
    "LazyConfigFeed.current",
    "SessionRatingHost.constructor",
    "SessionRatingHost.whenReady",
    "SessionRatingHost.evaluate",
    "SessionRatingHost.report",
    "SessionRatingHost.dispose",
    "SessionRatingHost.mountSession",
    "SessionRatingHost.unmountSession",
    "SessionRatingHost.track",
    "resumedAgentSeeds",
    "modelRouteOf",
    "readEnvironment",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SESSION_RATING_PREVIEW_ENV", "const"),
    ("SessionRatingHostOptions", "interface"),
    ("SessionRatingHost", "class"),
];

pub const SESSION_RATING_PREVIEW_ENV: &str = "KIMI_CODE_SESSION_RATING_PREVIEW";

pub const CLIENT_CONFIG_CACHE_DIR: &str = "cache/client-configs";

/// `MAIN_AGENT_ID` from agent-core.
pub const MAIN_AGENT_ID: &str = "main";

/// `join('cache', 'client-configs')`.
pub fn client_config_cache_dir(home_dir: &str) -> String {
    Path::new(home_dir).join(CLIENT_CONFIG_CACHE_DIR).to_string_lossy().into_owned()
}

/// `PREVIEW_SURVEY_POPUP_PAYLOAD`: the defaults with every wait gate opened.
pub fn preview_survey_popup_payload() -> SurveyPopupPayload {
    let mut payload = default_survey_popup_payload();
    payload.config.probability = 1.0;
    payload.config.min_time_before_feedback_ms = 0.0;
    payload.config.min_user_turns_before_feedback = 0;
    payload.config.min_time_between_feedback_ms = 0.0;
    payload.config.min_user_turns_between_feedback = 0;
    payload.config.min_time_between_global_feedback_ms = 0.0;
    payload
}

// ---------------------------------------------------------------------------
// Value shapes shared with the agent-core services
// ---------------------------------------------------------------------------

/// One `AgentMeta` of the persisted session metadata.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentMeta {
    pub r#type: Option<String>,
    pub labels: Option<HashMap<String, String>>,
    pub swarm_item: Option<String>,
}

impl AgentMeta {
    fn label(&self, key: &str) -> Option<String> {
        self.labels.as_ref().and_then(|labels| labels.get(key)).cloned()
    }
}

/// `SessionMeta` fields the host reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionMeta {
    pub agents: Option<HashMap<String, AgentMeta>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallStartedEvent {
    pub tool_call_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolResultEvent {
    pub tool_call_id: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubagentSpawnedEvent {
    pub parent_tool_call_id: String,
    pub swarm_index: Option<f64>,
    pub model: Option<String>,
}

/// `usage.total` of `ISessionUsageService`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TokenTotal {
    pub input_other: f64,
    pub output: f64,
    pub input_cache_read: Option<f64>,
    pub input_cache_creation: Option<f64>,
}

impl TokenTotal {
    /// `inputOther + output + (inputCacheRead ?? 0) + (inputCacheCreation ?? 0)`.
    pub fn cumulative_tokens(&self) -> f64 {
        self.input_other
            + self.output
            + self.input_cache_read.unwrap_or(0.0)
            + self.input_cache_creation.unwrap_or(0.0)
    }
}

/// One `IModelCatalog.get(alias)` entry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelEntry {
    pub name: String,
    pub base_url: Option<String>,
}

/// `CoreTurnStarted`: the origin of a started turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreTurnStarted {
    pub origin: Option<Value>,
}

/// `envelope.committed` of an ended turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnEndedEnvelope {
    pub trace_id: Option<String>,
    pub request_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoreTurnEnded {
    pub committed: Option<TurnEndedEnvelope>,
}

/// `AgentContext` from agent-core.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentContext {
    pub agent_id: String,
    pub generation: f64,
}

pub type Listener = Rc<dyn Fn()>;
pub type Disposer = Box<dyn Fn()>;

/// `ISessionScopeHandle` listed by the manager.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionHandle {
    pub id: String,
}

/// The `onDidCreateScope` callback of a will-create event.
pub type ScopeCreatedHook = Rc<dyn Fn(SessionHandle)>;
/// The `onSessionDispose` callback of a will-create event.
pub type SessionDisposeHook = Rc<dyn Fn()>;

/// `SessionWillCreateEvent`: the session id plus its two hooks.
pub struct WillCreateSessionEvent {
    pub session_id: String,
    pub on_did_create_scope: Rc<dyn Fn(ScopeCreatedHook)>,
    pub on_session_dispose: Rc<dyn Fn(SessionDisposeHook)>,
}

/// `SessionCreatedEvent`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreatedSessionEvent {
    pub session_id: String,
    pub source: String,
}

/// `AgentScopeCreatedEvent`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentScopeCreatedEvent {
    pub context: AgentContext,
    pub handle: String,
}

/// `agentContextOf(handle)`.
pub fn agent_context_of(agent: &dyn SessionRatingAgentHost) -> AgentContext {
    agent.agent_context()
}

// ---------------------------------------------------------------------------
// Host contracts (agent-core services, node fs, timers)
// ---------------------------------------------------------------------------

/// `IDisposable`.
pub trait SessionSubscription {
    fn dispose(&mut self);
}

impl<F: Fn() + 'static> SessionSubscription for F {
    fn dispose(&mut self) {
        (*self)()
    }
}

/// `IAgentLifecycleService` of one session.
pub trait AgentLifecycleHost {
    fn handle_of(&self, agent_id: &str) -> Option<String>;
    fn on_did_create_scope(&self, listener: Rc<dyn Fn(AgentScopeCreatedEvent)>) -> Disposer;
    fn on_did_close(&self, listener: Rc<dyn Fn(AgentContext)>) -> Disposer;
}

#[derive(Default)]
pub struct DesktopAgentLifecycleHost {
    pub handles: std::collections::BTreeMap<String, String>,
}

impl AgentLifecycleHost for DesktopAgentLifecycleHost {
    fn handle_of(&self, agent_id: &str) -> Option<String> {
        self.handles.get(agent_id).cloned()
    }
    fn on_did_create_scope(&self, _listener: Rc<dyn Fn(AgentScopeCreatedEvent)>) -> Disposer {
        Box::new(|| {})
    }
    fn on_did_close(&self, _listener: Rc<dyn Fn(AgentContext)>) -> Disposer {
        Box::new(|| {})
    }
}

/// `IAgentScopeHandle` accessors read through the agent-core accessor.
pub trait SessionRatingAgentHost {
    fn event_dispatcher(&self) -> Option<Rc<RefCell<dyn SurveyEventDispatcher>>>;
    fn on_core_turn_lifecycle(
        &self,
        on_started: Rc<dyn Fn(CoreTurnStarted)>,
        on_ended: Rc<dyn Fn(CoreTurnEnded)>,
        fallback_message: Rc<dyn Fn() -> Option<Value>>,
    ) -> Disposer;
    fn subscribe_tool_call_started(&self, listener: Rc<dyn Fn(ToolCallStartedEvent)>) -> Disposer;
    fn subscribe_tool_result(&self, listener: Rc<dyn Fn(ToolResultEvent)>) -> Disposer;
    fn subscribe_subagent_spawned(&self, listener: Rc<dyn Fn(SubagentSpawnedEvent)>) -> Disposer;
    fn subscribe_compaction_completed(&self, listener: Listener) -> Disposer;
    fn last_user_message(&self) -> Option<Value>;
    fn agent_context(&self) -> AgentContext;
    fn model_alias(&self) -> String;
    fn effective_thinking_level(&self) -> String;
    fn permission_mode(&self) -> String;
    fn loop_running(&self) -> bool;
    fn compacting(&self) -> bool;
    fn session_total(&self) -> Option<TokenTotal>;
    fn context_tokens(&self) -> f64;
    fn model_catalog_get(&self, alias: &str) -> Result<ModelEntry, String>;
}

#[derive(Default)]
pub struct DesktopSessionRatingAgentHost {
    pub context: AgentContext,
    pub model_alias: String,
    pub thinking_level: String,
    pub permission_mode: String,
    pub running: bool,
    pub compacting: bool,
}

impl SessionRatingAgentHost for DesktopSessionRatingAgentHost {
    fn event_dispatcher(&self) -> Option<Rc<RefCell<dyn SurveyEventDispatcher>>> { None }
    fn on_core_turn_lifecycle(
        &self,
        _on_started: Rc<dyn Fn(CoreTurnStarted)>,
        _on_ended: Rc<dyn Fn(CoreTurnEnded)>,
        _fallback_message: Rc<dyn Fn() -> Option<Value>>,
    ) -> Disposer {
        Box::new(|| {})
    }
    fn subscribe_tool_call_started(&self, _listener: Rc<dyn Fn(ToolCallStartedEvent)>) -> Disposer {
        Box::new(|| {})
    }
    fn subscribe_tool_result(&self, _listener: Rc<dyn Fn(ToolResultEvent)>) -> Disposer {
        Box::new(|| {})
    }
    fn subscribe_subagent_spawned(&self, _listener: Rc<dyn Fn(SubagentSpawnedEvent)>) -> Disposer {
        Box::new(|| {})
    }
    fn subscribe_compaction_completed(&self, _listener: Listener) -> Disposer {
        Box::new(|| {})
    }
    fn last_user_message(&self) -> Option<Value> { None }
    fn agent_context(&self) -> AgentContext { self.context.clone() }
    fn model_alias(&self) -> String { self.model_alias.clone() }
    fn effective_thinking_level(&self) -> String { self.thinking_level.clone() }
    fn permission_mode(&self) -> String { self.permission_mode.clone() }
    fn loop_running(&self) -> bool { self.running }
    fn compacting(&self) -> bool { self.compacting }
    fn session_total(&self) -> Option<TokenTotal> { None }
    fn context_tokens(&self) -> f64 { 0.0 }
    fn model_catalog_get(&self, alias: &str) -> Result<ModelEntry, String> {
        Err(format!("model '{}' not found in local catalog", alias))
    }
}

/// The agent-core `Scope` / `accessor` surface plus node services the host
/// reads. Implemented by the desktop/kap-server wiring; tests use a fake.
pub trait SessionRatingHostEnvironment {
    fn env(&self, name: &str) -> Option<String>;
    fn home_dir(&self) -> String;
    fn setting(&self, key: &str) -> Value;

    fn region_source(&self) -> Arc<dyn Fn() -> String + Send + Sync>;
    fn region_async(&self) -> String;
    fn cached_access_token(&self) -> Option<String>;

    fn list_sessions(&self) -> Vec<SessionHandle>;
    fn on_will_create_session(
        &self,
        listener: Rc<dyn Fn(WillCreateSessionEvent)>,
    ) -> Option<Box<dyn SessionSubscription>>;
    fn on_did_create_session(
        &self,
        listener: Rc<dyn Fn(CreatedSessionEvent)>,
    ) -> Option<Box<dyn SessionSubscription>>;
    fn on_will_close_session(
        &self,
        listener: Rc<dyn Fn(String)>,
    ) -> Option<Box<dyn SessionSubscription>>;

    fn telemetry_tracker(&self, session_id: &str) -> RatingTracker;
    fn session_agent_lifecycle(&self, session_id: &str) -> Rc<dyn AgentLifecycleHost>;
    fn read_session_meta(&self, session_id: &str) -> Option<SessionMeta>;
    fn agent(&self, session_id: &str, agent_id: &str) -> Option<Rc<dyn SessionRatingAgentHost>>;
}

// ---------------------------------------------------------------------------
// `memoryCooldownStore()`
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct MemoryCooldownStore {
    last_shown_time: RefCell<Option<f64>>,
}

impl MemoryCooldownStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl RatingCooldownStore for MemoryCooldownStore {
    fn read(&self) -> Option<f64> {
        *self.last_shown_time.borrow()
    }

    fn write(&self, value: f64) {
        *self.last_shown_time.borrow_mut() = Some(value);
    }
}

// ---------------------------------------------------------------------------
// `LazyConfigFeed`
// ---------------------------------------------------------------------------

/// `LazyConfigFeed`: creates the underlying feed on first use.
pub struct LazyConfigFeed {
    feed: Option<SurveyPopupConfigFeed>,
    create: Box<dyn FnMut() -> SurveyPopupConfigFeed>,
}

impl LazyConfigFeed {
    pub fn new(create: Box<dyn FnMut() -> SurveyPopupConfigFeed>) -> Self {
        Self { feed: None, create }
    }

    fn current(&mut self) -> &mut SurveyPopupConfigFeed {
        if self.feed.is_none() {
            let created = (self.create)();
            self.feed = Some(created);
        }
        self.feed.as_mut().expect("lazy config feed")
    }
}

impl RatingConfigFeed for LazyConfigFeed {
    fn ready_for_evaluation(&mut self) -> bool {
        self.current().ready_for_evaluation()
    }

    fn payload(&mut self) -> SurveyPopupPayload {
        self.current().payload()
    }
}

/// `new SurveyPopupConfigFeed({ peek: () => PREVIEW_SURVEY_POPUP_PAYLOAD,
/// isFresh: () => true, region: () => '' })`.
pub fn preview_config_feed() -> SurveyPopupConfigFeed {
    SurveyPopupConfigFeed::new(SurveyPopupConfigFeedDeps {
        peek: Box::new(preview_survey_popup_payload),
        is_fresh: Box::new(|| true),
        region: Box::new(String::new),
        refresh: None,
        now: None,
    })
}

/// `RatingConfigFeed` for a shared feed handle.
impl RatingConfigFeed for Rc<RefCell<dyn RatingConfigFeed>> {
    fn ready_for_evaluation(&mut self) -> bool {
        self.borrow_mut().ready_for_evaluation()
    }

    fn payload(&mut self) -> SurveyPopupPayload {
        self.borrow_mut().payload()
    }
}

/// `RatingCooldownStore` for a shared store handle.
impl RatingCooldownStore for Rc<dyn RatingCooldownStore> {
    fn read(&self) -> Option<f64> {
        (**self).read()
    }

    fn write(&self, last_shown_time: f64) {
        (**self).write(last_shown_time)
    }
}

// ---------------------------------------------------------------------------
// `SessionRatingHostOptions`
// ---------------------------------------------------------------------------

pub struct SessionRatingHostOptions {
    pub telemetry_disabled: Arc<dyn Fn() -> bool + Send + Sync>,
    pub preview: Option<bool>,
    pub log: Option<Arc<dyn Fn(&str, &Map<String, Value>) + Send + Sync>>,
}

impl Default for SessionRatingHostOptions {
    fn default() -> Self {
        Self {
            telemetry_disabled: Arc::new(|| false),
            preview: None,
            log: None,
        }
    }
}

// ---------------------------------------------------------------------------
// `resumedAgentSeeds`
// ---------------------------------------------------------------------------

/// `resumedAgentSeeds(agents)`: one seed per persisted agent; the type falls
/// back from the id and labels win over the meta fields.
pub fn resumed_agent_seeds(agents: &HashMap<String, AgentMeta>) -> HashMap<String, ResumedAgentSeed> {
    let mut seeds = HashMap::new();
    for (agent_id, agent) in agents {
        let default_type = if agent_id == MAIN_AGENT_ID { "main" } else { "sub" };
        seeds.insert(
            agent_id.clone(),
            ResumedAgentSeed {
                r#type: agent.r#type.clone().unwrap_or_else(|| default_type.to_string()),
                profile_name: agent.label("profileName"),
                swarm_item: agent.label("swarmItem").or_else(|| agent.swarm_item.clone()),
                session_init: agent.label("sessionInit"),
            },
        );
    }
    seeds
}

// ---------------------------------------------------------------------------
// `modelRouteOf`
// ---------------------------------------------------------------------------

/// `modelRouteOf(agent, alias)`: the catalog entry, or an empty route when
/// the catalog throws.
pub fn model_route_of(agent: &dyn SessionRatingAgentHost, alias: &str) -> RatingModelRoute {
    match agent.model_catalog_get(alias) {
        Ok(model) => RatingModelRoute {
            model_id: Some(model.name),
            base_url: model.base_url,
        },
        Err(_) => RatingModelRoute { model_id: None, base_url: None },
    }
}

// ---------------------------------------------------------------------------
// `readEnvironment`
// ---------------------------------------------------------------------------

/// The environment without the host-supplied flags.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RatingEnvironmentBase {
    pub session_id: String,
    pub current_model: String,
    pub model: RatingModelRoute,
    pub cumulative_tokens: f64,
    pub context_tokens: f64,
    pub permission_mode: String,
    pub thinking_effort: String,
    pub busy: bool,
    pub history_user_turn_count: Option<f64>,
}

/// `readEnvironment(sessionId, agent, userTurnsObserved, sessionUserTurns)`.
pub fn read_environment(
    session_id: &str,
    agent: Option<&dyn SessionRatingAgentHost>,
    user_turns_observed: f64,
    session_user_turns: Option<f64>,
) -> RatingEnvironmentBase {
    let Some(agent) = agent else {
        return RatingEnvironmentBase {
            session_id: session_id.to_string(),
            current_model: String::new(),
            model: RatingModelRoute { model_id: None, base_url: None },
            cumulative_tokens: 0.0,
            context_tokens: 0.0,
            permission_mode: String::new(),
            thinking_effort: String::new(),
            busy: false,
            history_user_turn_count: None,
        };
    };
    let _context = agent_context_of(agent);
    let alias = agent.model_alias();
    let total = agent.session_total();
    RatingEnvironmentBase {
        session_id: session_id.to_string(),
        current_model: alias.clone(),
        model: model_route_of(agent, &alias),
        cumulative_tokens: total.map(|total| total.cumulative_tokens()).unwrap_or(0.0),
        context_tokens: agent.context_tokens(),
        permission_mode: agent.permission_mode(),
        thinking_effort: agent.effective_thinking_level(),
        busy: agent.loop_running() || agent.compacting(),
        history_user_turn_count: session_user_turns.map(|turns| turns - user_turns_observed),
    }
}

// ---------------------------------------------------------------------------
// ClientConfigClient -> SurveyPopupConfigClient
// ---------------------------------------------------------------------------

/// `surveyPopupConfigSchema` as a `ClientConfigSchema`.
pub struct SurveyPopupConfigSchema;

impl ClientConfigSchema for SurveyPopupConfigSchema {
    fn safe_parse(&self, data: &Value) -> Option<Value> {
        Some(Value::Object(parse_survey_popup_partial(data)))
    }
}

/// Adapts the node `ClientConfigClient` to the survey feed's client trait.
pub struct ClientConfigSurveyClient {
    client: Rc<ClientConfigClient>,
}

impl ClientConfigSurveyClient {
    pub fn new(client: Rc<ClientConfigClient>) -> Self {
        Self { client }
    }
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f64)
        .unwrap_or(0.0)
}

impl SurveyPopupConfigClient for ClientConfigSurveyClient {
    fn get(&mut self, name: &str, options: &ClientConfigFetchOptions) -> Result<Option<Map<String, Value>>, String> {
        let fetch_options = ClientConfigsFetchOptions {
            access_token: options.access_token.clone(),
            ..Default::default()
        };
        Ok(self
            .client
            .get(name, &SurveyPopupConfigSchema, &fetch_options)
            .and_then(|value| value.as_object().cloned()))
    }

    fn peek(&self, name: &str, now: Option<f64>) -> Option<Map<String, Value>> {
        self.client
            .peek(name, &SurveyPopupConfigSchema, now.unwrap_or_else(now_ms), None)
            .and_then(|value| value.as_object().cloned())
    }

    fn region(&self) -> String {
        self.client.region()
    }

    fn reset(&mut self, name: &str) {
        self.client.reset(Some(name), None);
    }
}

// ---------------------------------------------------------------------------
// `SessionRatingHost`
// ---------------------------------------------------------------------------

/// Mutable per-session wiring; mirrors the local variables `mountSession`
/// closes over.
#[derive(Default)]
struct Wiring {
    main_agent: Option<String>,
    survey_turns: Option<Rc<MountedSurveyTurnCounter>>,
    main_agent_events: Option<Rc<dyn Fn()>>,
    user_turns_observed: f64,
    resumed_agents: Option<HashMap<String, ResumedAgentSeed>>,
    history_attached: bool,
}

/// `MountedSession`; `ready()` is the host's `whenReady`.
struct MountedSession {
    mount: Rc<RefCell<SessionRatingMountImpl>>,
    disposables: Vec<Disposer>,
    recover: bool,
    wiring: Rc<RefCell<Wiring>>,
}

type SessionCell = Rc<RefCell<MountedSession>>;

/// Insertion-ordered session map, mirroring the TS `Map` iteration order.
#[derive(Default)]
struct SessionMap {
    order: Vec<String>,
    entries: HashMap<String, SessionCell>,
}

impl SessionMap {
    fn contains_key(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn get(&self, key: &str) -> Option<&SessionCell> {
        self.entries.get(key)
    }

    fn insert(&mut self, key: String, value: SessionCell) {
        if !self.entries.contains_key(&key) {
            self.order.push(key.clone());
        }
        self.entries.insert(key, value);
    }

    fn remove(&mut self, key: &str) -> Option<SessionCell> {
        let removed = self.entries.remove(key);
        if removed.is_some() {
            self.order.retain(|candidate| candidate != key);
        }
        removed
    }

    fn values(&self) -> Vec<SessionCell> {
        self.order.iter().filter_map(|key| self.entries.get(key).cloned()).collect()
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn clear(&mut self) {
        self.order.clear();
        self.entries.clear();
    }
}

/// Everything the manager callbacks need from the host.
struct HostCore {
    environment: Rc<dyn SessionRatingHostEnvironment>,
    sessions: RefCell<SessionMap>,
    subscriptions: RefCell<Vec<Box<dyn SessionSubscription>>>,
    preview: bool,
    config: Rc<RefCell<dyn RatingConfigFeed>>,
    cooldown: Rc<dyn RatingCooldownStore>,
    ledger: Rc<RefCell<SessionRatingLedger>>,
    options: Arc<SessionRatingHostOptions>,
}

/// What `attach` needs, shared by the agent-lifecycle listeners.
#[derive(Clone)]
struct MountContext {
    session_id: String,
    mount: Rc<RefCell<SessionRatingMountImpl>>,
    wiring: Rc<RefCell<Wiring>>,
}

/// The TS host shares one `SessionRatingLedger` instance between `report` and
/// every mount. The fork's `SessionRatingDeps` takes the ledger by value, so
/// each mount gets its own instance built from the same telemetry/time
/// closures and the host keeps one for `report`.
fn ledger_for(options: &Arc<SessionRatingHostOptions>) -> SessionRatingLedger {
    let telemetry_disabled = options.telemetry_disabled.clone();
    SessionRatingLedger::new(
        move || {
            let check: &dyn Fn() -> bool = &*telemetry_disabled;
            check()
        },
        None,
    )
}

pub struct SessionRatingHost {
    core: Rc<HostCore>,
}

impl SessionRatingHost {
    /// Alias for `new`, matching the TS `SessionRatingHost.constructor` audit name.
    pub fn constructor(environment: Rc<dyn SessionRatingHostEnvironment>, options: SessionRatingHostOptions) -> Self {
        Self::new(environment, options)
    }

    /// `new SessionRatingHost(core, options)`.
    pub fn new(environment: Rc<dyn SessionRatingHostEnvironment>, options: SessionRatingHostOptions) -> Self {
        let options = Arc::new(options);
        let ledger = Rc::new(RefCell::new(ledger_for(&options)));
        let preview = options.preview == Some(true);
        let config: Rc<RefCell<dyn RatingConfigFeed>>;
        let cooldown: Rc<dyn RatingCooldownStore>;
        if preview {
            config = Rc::new(RefCell::new(preview_config_feed()));
            cooldown = Rc::new(MemoryCooldownStore::new());
        } else {
            let home_dir = environment.home_dir();
            let base_url_override = environment.env("KIMI_CODE_BASE_URL");
            let client = ClientConfigClient::new(ClientConfigEnvironment {
                region: environment.region_source(),
                base_url_override: Arc::new(move || base_url_override.clone()),
                cache_dir: Arc::new(move || Some(client_config_cache_dir(&home_dir))),
            });
            let survey_client: Rc<RefCell<dyn SurveyPopupConfigClient>> =
                Rc::new(RefCell::new(ClientConfigSurveyClient::new(Rc::new(client))));
            let token_environment = environment.clone();
            let lazy = LazyConfigFeed::new(Box::new(move || {
                let token_environment = token_environment.clone();
                cloud_survey_popup_config_feed(
                    Box::new(SharedSurveyClient { client: survey_client.clone() }),
                    Some(Box::new(move || {
                        let _ = token_environment.region_async();
                        token_environment.cached_access_token()
                    })),
                )
            }));
            config = Rc::new(RefCell::new(lazy));
            cooldown = Rc::new(rating_cooldown_file(Path::new(&environment.home_dir())));
        }
        let core = Rc::new(HostCore {
            environment,
            sessions: RefCell::new(SessionMap::default()),
            subscriptions: RefCell::new(Vec::new()),
            preview,
            config,
            cooldown,
            ledger,
            options,
        });
        subscribe(&core);
        let handles = core.environment.list_sessions();
        for handle in handles {
            let id = handle.id.clone();
            mount_session(&core, &id, handle);
        }
        Self { core }
    }

    /// `whenReady(sessionId)`. The TS version awaits `metadataReady` and
    /// `historyReady`; this port runs the same continuation synchronously
    /// once the survey-turn history has attached.
    pub fn when_ready(&self, session_id: &str) {
        let session = match self.core.sessions.borrow().get(session_id) {
            Some(session) => session.clone(),
            None => return,
        };
        let session = session.borrow();
        if !session.recover || !session.wiring.borrow().history_attached {
            return;
        }
        let recovery = session
            .wiring
            .borrow()
            .survey_turns
            .as_ref()
            .and_then(|counter| counter.recovery());
        if let Some(recovery) = recovery {
            session.mount.borrow_mut().recover(recovery);
        }
    }

    pub fn evaluate(&self, session_id: &str) -> Option<RatingOffer> {
        let session = self.core.sessions.borrow().get(session_id).cloned()?;
        let session = session.borrow();
        let mut mount = session.mount.borrow_mut();
        mount.evaluate()
    }

    pub fn report(&self, session_id: &str, report: &Value) {
        self.core.ledger.borrow_mut().report(session_id, report);
    }

    /// `SessionRatingHost.track`: routes preview events to the log and all
    /// other events to the session telemetry tracker.
    pub fn track(&self, session_id: &str, event: &str, properties: &Value) {
        let telemetry = self.core.environment.telemetry_tracker(session_id);
        track_event(
            self.core.preview,
            self.core.options.log.as_ref(),
            &telemetry,
            event,
            properties,
        );
    }

    /// `dispose()`: drop the manager subscriptions, end every mount and
    /// clear the ledger.
    pub fn dispose(&self) {
        let subscriptions: Vec<Box<dyn SessionSubscription>> =
            self.core.subscriptions.borrow_mut().drain(..).collect();
        for mut subscription in subscriptions {
            subscription.dispose();
        }
        let sessions: Vec<SessionCell> = self.core.sessions.borrow().values();
        for session in sessions {
            let session = session.borrow();
            session.mount.borrow_mut().end();
            for disposable in &session.disposables {
                let dispose: &dyn Fn() = &**disposable;
                dispose();
            }
        }
        self.core.sessions.borrow_mut().clear();
        self.core.ledger.borrow_mut().clear();
    }

    pub fn sessions_len(&self) -> usize {
        self.core.sessions.borrow().len()
    }

    pub fn is_mounted(&self, session_id: &str) -> bool {
        self.core.sessions.borrow().contains_key(session_id)
    }
}

/// `track`: preview logs instead of sending telemetry.
fn track_event(
    preview: bool,
    log: Option<&Arc<dyn Fn(&str, &Map<String, Value>) + Send + Sync>>,
    telemetry: &RatingTracker,
    event: &str,
    properties: &Value,
) {
    if preview {
        if let Some(log) = log {
            let mut fields = Map::new();
            fields.insert("event".into(), Value::String(event.to_string()));
            if let Some(object) = properties.as_object() {
                for (key, value) in object {
                    fields.insert(key.clone(), value.clone());
                }
            }
            let log: &dyn Fn(&str, &Map<String, Value>) = &**log;
            log("session rating preview event", &fields);
        }
        return;
    }
    let telemetry: &dyn Fn(&str, &Value, &Value) = &**telemetry;
    telemetry(event, properties, &Value::Null);
}

// ---------------------------------------------------------------------------
// Manager subscriptions and per-session mounting
// ---------------------------------------------------------------------------

fn subscribe(core: &Rc<HostCore>) {
    let environment = core.environment.clone();

    let weak = Rc::downgrade(core);
    let will_create = environment.on_will_create_session(Rc::new(move |event: WillCreateSessionEvent| {
        let Some(core) = weak.upgrade() else { return };
        let session_id = event.session_id.clone();
        let scope_core = core.clone();
        let scope_session = session_id.clone();
        let on_scope: &dyn Fn(ScopeCreatedHook) = &*event.on_did_create_scope;
        on_scope(Rc::new(move |handle: SessionHandle| {
            mount_session(&scope_core, &scope_session, handle);
        }));
        let dispose_core = core;
        let on_dispose: &dyn Fn(SessionDisposeHook) = &*event.on_session_dispose;
        on_dispose(Rc::new(move || {
            unmount_session(&dispose_core, &session_id);
        }));
    }));

    let weak = Rc::downgrade(core);
    let created = environment.on_did_create_session(Rc::new(move |event: CreatedSessionEvent| {
        let Some(core) = weak.upgrade() else { return };
        mount_session(&core, &event.session_id, SessionHandle { id: event.session_id.clone() });
        let session = core.sessions.borrow().get(&event.session_id).cloned();
        if let Some(session) = session {
            session.borrow_mut().recover = event.source == "reclaimed";
        }
    }));

    let weak = Rc::downgrade(core);
    let closing = environment.on_will_close_session(Rc::new(move |session_id: String| {
        let Some(core) = weak.upgrade() else { return };
        unmount_session(&core, &session_id);
    }));

    if let Some(subscription) = will_create {
        core.subscriptions.borrow_mut().push(subscription);
    }
    if let Some(subscription) = created {
        core.subscriptions.borrow_mut().push(subscription);
    }
    if let Some(subscription) = closing {
        core.subscriptions.borrow_mut().push(subscription);
    }
}

fn mount_session(core: &Rc<HostCore>, session_id: &str, handle: SessionHandle) {
    let already_mounted = core.sessions.borrow().contains_key(session_id);
    if already_mounted {
        return;
    }
    let resumed_agents = core
        .environment
        .read_session_meta(session_id)
        .map(|meta| resumed_agent_seeds(&meta.agents.unwrap_or_default()));
    let wiring = Rc::new(RefCell::new(Wiring { resumed_agents, ..Default::default() }));
    let mount: Rc<RefCell<SessionRatingMountImpl>> =
        Rc::new(RefCell::new(mount_session_rating(SessionRatingDeps {
            environment: {
                let weak = Rc::downgrade(core);
                let session_id = session_id.to_string();
                let wiring = wiring.clone();
                Box::new(move || match weak.upgrade() {
                    Some(core) => rating_environment(&core, &session_id, &wiring),
                    None => empty_rating_environment(&session_id),
                })
            },
            config: Box::new(core.config.clone()),
            cooldown: Box::new(core.cooldown.clone()),
            ledger: ledger_for(&core.options),
            track: {
                let preview = core.preview;
                let log = core.options.log.clone();
                let telemetry = core.environment.telemetry_tracker(session_id);
                Arc::new(move |event: &str, properties: &Value, _context: &Value| {
                    track_event(preview, log.as_ref(), &telemetry, event, properties);
                })
            },
            now: None,
            wall_now: None,
            random: None,
            appearance_id: None,
        })));
    let context = MountContext {
        session_id: session_id.to_string(),
        mount: mount.clone(),
        wiring: wiring.clone(),
    };
    let agents = core.environment.session_agent_lifecycle(session_id);
    if let Some(existing) = agents.handle_of(MAIN_AGENT_ID) {
        attach_agent(core, &context, &existing);
    }

    let mut disposables: Vec<Disposer> = Vec::new();
    {
        let weak = Rc::downgrade(core);
        let listener_context = context.clone();
        disposables.push(agents.on_did_create_scope(Rc::new(move |event: AgentScopeCreatedEvent| {
            if event.context.agent_id != MAIN_AGENT_ID {
                return;
            }
            let Some(core) = weak.upgrade() else { return };
            attach_agent(&core, &listener_context, &event.handle);
        })));
    }
    {
        let wiring = wiring.clone();
        disposables.push(agents.on_did_close(Rc::new(move |context: AgentContext| {
            if context.agent_id != MAIN_AGENT_ID {
                return;
            }
            let events = wiring.borrow_mut().main_agent_events.take();
            if let Some(events) = events {
                let dispose: &dyn Fn() = &*events;
                dispose();
            }
            let mut wiring = wiring.borrow_mut();
            wiring.main_agent = None;
            wiring.survey_turns = None;
        })));
    }
    {
        let wiring = wiring.clone();
        disposables.push(Box::new(move || {
            let events = wiring.borrow().main_agent_events.clone();
            if let Some(events) = events {
                let dispose: &dyn Fn() = &*events;
                dispose();
            }
        }));
    }
    let key = session_id.to_string();
    core.sessions
        .borrow_mut()
        .insert(key, Rc::new(RefCell::new(MountedSession { mount, disposables, recover: false, wiring })));
    let _ = handle;
}

fn unmount_session(core: &Rc<HostCore>, session_id: &str) {
    let session = core.sessions.borrow_mut().remove(session_id);
    let Some(session) = session else { return };
    let session = session.borrow();
    session.mount.borrow_mut().end();
    for disposable in &session.disposables {
        let dispose: &dyn Fn() = &**disposable;
        dispose();
    }
}

fn empty_rating_environment(session_id: &str) -> RatingEnvironment {
    let base = read_environment(session_id, None, 0.0, None);
    RatingEnvironment {
        session_id: base.session_id,
        current_model: base.current_model,
        model: base.model,
        cumulative_tokens: base.cumulative_tokens,
        context_tokens: base.context_tokens,
        permission_mode: base.permission_mode,
        thinking_effort: base.thinking_effort,
        busy: base.busy,
        telemetry_disabled: false,
        rating_disabled: false,
        history_user_turn_count: base.history_user_turn_count,
        resumed_agents: None,
    }
}

fn rating_environment(core: &HostCore, session_id: &str, wiring: &Rc<RefCell<Wiring>>) -> RatingEnvironment {
    let (main_agent, user_turns_observed, session_user_turns, resumed_agents) = {
        let wiring = wiring.borrow();
        (
            wiring.main_agent.clone(),
            wiring.user_turns_observed,
            wiring.survey_turns.as_ref().and_then(|counter| counter.count()),
            wiring.resumed_agents.clone(),
        )
    };
    let agent = main_agent
        .as_deref()
        .and_then(|agent_id| core.environment.agent(session_id, agent_id));
    let base = read_environment(session_id, agent.as_deref(), user_turns_observed, session_user_turns);
    RatingEnvironment {
        session_id: base.session_id,
        current_model: base.current_model,
        model: base.model,
        cumulative_tokens: base.cumulative_tokens,
        context_tokens: base.context_tokens,
        permission_mode: base.permission_mode,
        thinking_effort: base.thinking_effort,
        busy: base.busy,
        telemetry_disabled: {
            let check: &dyn Fn() -> bool = &*core.options.telemetry_disabled;
            check()
        },
        rating_disabled: core.environment.setting("disableFeedbackSurvey") == Value::Bool(true),
        history_user_turn_count: base.history_user_turn_count,
        resumed_agents,
    }
}

fn attach_agent(core: &HostCore, context: &MountContext, agent_id: &str) {
    let previous = context.wiring.borrow_mut().main_agent_events.take();
    if let Some(previous) = previous {
        let dispose: &dyn Fn() = &*previous;
        dispose();
    }
    context.wiring.borrow_mut().main_agent = Some(agent_id.to_string());
    let Some(agent) = core.environment.agent(&context.session_id, agent_id) else {
        context.wiring.borrow_mut().survey_turns = None;
        return;
    };

    let counter = agent
        .event_dispatcher()
        .map(|dispatcher| Rc::new(mount_survey_turn_counter(dispatcher)));
    let history_ready = match &counter {
        Some(counter) => match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            counter.resolve_attachment()
        })) {
            Ok(()) => true,
            Err(payload) => {
                let message = payload
                    .downcast_ref::<&str>()
                    .map(|value| value.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "unknown error".to_string());
                if let Some(log) = &core.options.log {
                    let mut properties = Map::new();
                    properties.insert("error".into(), Value::String(message));
                    let log: &dyn Fn(&str, &Map<String, Value>) = &**log;
                    log("session rating history unavailable", &properties);
                }
                false
            }
        },
        None => true,
    };
    {
        let mut wiring = context.wiring.borrow_mut();
        wiring.survey_turns = counter.clone();
        wiring.history_attached = history_ready;
    }

    let mut subscriptions: Vec<Disposer> = Vec::new();
    if let Some(counter) = counter {
        subscriptions.push(Box::new(move || counter.dispose()));
    }

    {
        let mount_started = context.mount.clone();
        let wiring_started = context.wiring.clone();
        let on_started = Rc::new(move |started: CoreTurnStarted| {
            if is_survey_turn_origin(started.origin.as_ref()) == Some(true) {
                wiring_started.borrow_mut().user_turns_observed += 1.0;
            }
            mount_started
                .borrow_mut()
                .observe(SessionFact::TurnStarted { origin: started.origin.clone() });
        });
        let mount_ended = context.mount.clone();
        let on_ended = Rc::new(move |ended: CoreTurnEnded| {
            let trace_id = ended
                .committed
                .as_ref()
                .and_then(|committed| committed.trace_id.clone().or_else(|| committed.request_id.clone()));
            mount_ended.borrow_mut().observe(SessionFact::TurnEnded { trace_id });
        });
        let fallback_agent = agent.clone();
        let fallback_message = Rc::new(move || fallback_agent.last_user_message());
        subscriptions.push(agent.on_core_turn_lifecycle(on_started, on_ended, fallback_message));
    }
    {
        let mount = context.mount.clone();
        subscriptions.push(agent.subscribe_tool_call_started(Rc::new(move |event: ToolCallStartedEvent| {
            mount.borrow_mut().observe(SessionFact::ToolCallStarted {
                tool_call_id: event.tool_call_id,
                tool_name: event.name,
            });
        })));
    }
    {
        let mount = context.mount.clone();
        subscriptions.push(agent.subscribe_tool_result(Rc::new(move |event: ToolResultEvent| {
            mount
                .borrow_mut()
                .observe(SessionFact::ToolCallEnded { tool_call_id: event.tool_call_id });
        })));
    }
    {
        let mount = context.mount.clone();
        subscriptions.push(agent.subscribe_subagent_spawned(Rc::new(move |event: SubagentSpawnedEvent| {
            mount.borrow_mut().observe(SessionFact::SubagentSpawned {
                parent_tool_call_id: if event.parent_tool_call_id.is_empty() {
                    None
                } else {
                    Some(event.parent_tool_call_id)
                },
                swarm_index: event.swarm_index,
                model: event.model,
            });
        })));
    }
    {
        let mount = context.mount.clone();
        subscriptions.push(agent.subscribe_compaction_completed(Rc::new(move || {
            mount.borrow_mut().observe(SessionFact::CompactionCompleted);
        })));
    }

    let aggregate: Rc<dyn Fn()> = Rc::new(move || {
        for subscription in &subscriptions {
            let dispose: &dyn Fn() = &**subscription;
            dispose();
        }
    });
    context.wiring.borrow_mut().main_agent_events = Some(aggregate);
}

// ---------------------------------------------------------------------------
// Cloud feed client sharing
// ---------------------------------------------------------------------------

/// Shares one survey config client between the cloud feed probes and refresh.
struct SharedSurveyClient {
    client: Rc<RefCell<dyn SurveyPopupConfigClient>>,
}

impl SurveyPopupConfigClient for SharedSurveyClient {
    fn get(&mut self, name: &str, options: &ClientConfigFetchOptions) -> Result<Option<Map<String, Value>>, String> {
        self.client.borrow_mut().get(name, options)
    }

    fn peek(&self, name: &str, now: Option<f64>) -> Option<Map<String, Value>> {
        self.client.borrow().peek(name, now)
    }

    fn region(&self) -> String {
        self.client.borrow().region()
    }

    fn reset(&mut self, name: &str) {
        self.client.borrow_mut().reset(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::Mutex;

    // -------------------- pure helpers --------------------

    #[core::prelude::v1::test]
    fn preview_payload_opens_every_wait_gate() {
        let payload = preview_survey_popup_payload();
        let defaults = default_survey_popup_payload();
        assert_eq!(payload.config.probability, 1.0);
        assert_eq!(payload.config.min_time_before_feedback_ms, 0.0);
        assert_eq!(payload.config.min_user_turns_before_feedback, 0);
        assert_eq!(payload.config.min_time_between_feedback_ms, 0.0);
        assert_eq!(payload.config.min_user_turns_between_feedback, 0);
        assert_eq!(payload.config.min_time_between_global_feedback_ms, 0.0);
        assert_eq!(payload.config.on_for_models, defaults.config.on_for_models);
        assert_eq!(payload.config.long_context_survey_threshold, defaults.config.long_context_survey_threshold);
        assert_eq!(payload.config.long_context_probability, defaults.config.long_context_probability);
    }

    #[core::prelude::v1::test]
    fn resumed_seeds_default_types_and_prefer_labels() {
        let mut agents = HashMap::new();
        agents.insert("main".to_string(), AgentMeta::default());
        agents.insert(
            "sub-1".to_string(),
            AgentMeta {
                r#type: Some("sub".to_string()),
                labels: Some(HashMap::from([
                    ("profileName".to_string(), "explore".to_string()),
                    ("swarmItem".to_string(), "item-label".to_string()),
                    ("sessionInit".to_string(), "yes".to_string()),
                ])),
                swarm_item: Some("item-field".to_string()),
            },
        );
        agents.insert(
            "sub-2".to_string(),
            AgentMeta { r#type: Some("independent".to_string()), swarm_item: Some("item-field".to_string()), ..Default::default() },
        );
        let seeds = resumed_agent_seeds(&agents);
        assert_eq!(seeds["main"].r#type, "main");
        assert_eq!(seeds["main"].profile_name, None);
        assert_eq!(seeds["main"].swarm_item, None);
        assert_eq!(seeds["sub-1"].profile_name.as_deref(), Some("explore"));
        assert_eq!(seeds["sub-1"].swarm_item.as_deref(), Some("item-label"));
        assert_eq!(seeds["sub-1"].session_init.as_deref(), Some("yes"));
        assert_eq!(seeds["sub-2"].r#type, "independent");
        assert_eq!(seeds["sub-2"].swarm_item.as_deref(), Some("item-field"));
        assert_eq!(seeds["sub-2"].session_init, None);

        let unknown = AgentMeta { r#type: None, ..Default::default() };
        let seeds = resumed_agent_seeds(&HashMap::from([("worker".to_string(), unknown)]));
        assert_eq!(seeds["worker"].r#type, "sub");
    }

    #[core::prelude::v1::test]
    fn token_total_treats_missing_cache_fields_as_zero() {
        let total = TokenTotal { input_other: 2.0, output: 3.0, input_cache_read: None, input_cache_creation: None };
        assert_eq!(total.cumulative_tokens(), 5.0);
        let total = TokenTotal { input_other: 2.0, output: 3.0, input_cache_read: Some(1.5), input_cache_creation: Some(0.5) };
        assert_eq!(total.cumulative_tokens(), 7.0);
    }

    #[core::prelude::v1::test]
    fn cache_dir_joins_home() {
        assert_eq!(
            client_config_cache_dir("C:/home"),
            Path::new("C:/home").join("cache/client-configs").to_string_lossy().into_owned()
        );
    }

    #[core::prelude::v1::test]
    fn memory_cooldown_store_round_trips() {
        let store = MemoryCooldownStore::new();
        assert_eq!(store.read(), None);
        store.write(123.0);
        assert_eq!(store.read(), Some(123.0));
        store.write(456.0);
        assert_eq!(store.read(), Some(456.0));
    }

    #[core::prelude::v1::test]
    fn lazy_config_feed_creates_once_on_first_use() {
        let created = Rc::new(Cell::new(0usize));
        let counter = created.clone();
        let mut feed = LazyConfigFeed::new(Box::new(move || {
            counter.set(counter.get() + 1);
            preview_config_feed()
        }));
        assert_eq!(created.get(), 0);
        assert!(feed.ready_for_evaluation());
        assert_eq!(created.get(), 1);
        let payload = feed.payload();
        assert_eq!(created.get(), 1);
        assert_eq!(payload.config.probability, 1.0);
    }

    #[core::prelude::v1::test]
    fn track_event_prefers_preview_log_and_spreads_properties_after_event() {
        let logged: Arc<Mutex<Vec<(String, Map<String, Value>)>>> = Arc::new(Mutex::new(Vec::new()));
        let log: Arc<dyn Fn(&str, &Map<String, Value>) + Send + Sync> = Arc::new({
            let logged = logged.clone();
            move |message, properties| logged.lock().unwrap().push((message.to_string(), properties.clone()))
        });
        let telemetry_calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
        let telemetry: RatingTracker = Arc::new({
            let calls = telemetry_calls.clone();
            move |event, properties, _context| calls.lock().unwrap().push((event.to_string(), properties.clone()))
        });
        let mut properties = Map::new();
        properties.insert("event_type".into(), Value::String("appeared".into()));
        track_event(true, Some(&log), &telemetry, "feedback_survey", &Value::Object(properties.clone()));
        assert!(telemetry_calls.lock().unwrap().is_empty());
        {
            let entries = logged.lock().unwrap();
            assert_eq!(entries.len(), 1);
            assert_eq!(entries[0].0, "session rating preview event");
            assert_eq!(entries[0].1["event"], "feedback_survey");
            assert_eq!(entries[0].1["event_type"], "appeared");
        }

        properties.insert("event".into(), Value::String("custom".into()));
        track_event(true, Some(&log), &telemetry, "feedback_survey", &Value::Object(properties.clone()));
        assert_eq!(logged.lock().unwrap()[1].1["event"], "custom");

        track_event(false, Some(&log), &telemetry, "feedback_survey", &Value::Object(properties));
        let calls = telemetry_calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "feedback_survey");
        assert_eq!(logged.lock().unwrap().len(), 2);
    }

    // -------------------- fake agent host --------------------

    #[derive(Default)]
    struct FakeDispatcher {
        phase: String,
        participant: RefCell<Option<SurveyTurnParticipant>>,
    }

    impl SurveyEventDispatcher for FakeDispatcher {
        fn restore_phase(&self) -> String {
            self.phase.clone()
        }

        fn attach(&mut self, participant: SurveyTurnParticipant) -> Box<dyn FnOnce()> {
            *self.participant.borrow_mut() = Some(participant);
            Box::new(|| {}) as Box<dyn FnOnce()>
        }
    }

    struct FakeAgent {
        context: AgentContext,
        alias: String,
        total: Option<TokenTotal>,
        context_tokens: f64,
        permission_mode: String,
        thinking: String,
        running: bool,
        compacting: bool,
        catalog: Result<ModelEntry, String>,
        dispatcher: Option<Rc<RefCell<dyn SurveyEventDispatcher>>>,
        turn_started: RefCell<Vec<Rc<dyn Fn(CoreTurnStarted)>>>,
        turn_ended: RefCell<Vec<Rc<dyn Fn(CoreTurnEnded)>>>,
        tool_started: RefCell<Vec<Rc<dyn Fn(ToolCallStartedEvent)>>>,
        tool_result: RefCell<Vec<Rc<dyn Fn(ToolResultEvent)>>>,
        subagent_spawned: RefCell<Vec<Rc<dyn Fn(SubagentSpawnedEvent)>>>,
        compaction: RefCell<Vec<Listener>>,
    }

    impl Default for FakeAgent {
        fn default() -> Self {
            Self {
                context: AgentContext::default(),
                alias: String::new(),
                total: None,
                context_tokens: 0.0,
                permission_mode: String::new(),
                thinking: String::new(),
                running: false,
                compacting: false,
                catalog: Err("missing".to_string()),
                dispatcher: None,
                turn_started: RefCell::new(Vec::new()),
                turn_ended: RefCell::new(Vec::new()),
                tool_started: RefCell::new(Vec::new()),
                tool_result: RefCell::new(Vec::new()),
                subagent_spawned: RefCell::new(Vec::new()),
                compaction: RefCell::new(Vec::new()),
            }
        }
    }

    impl FakeAgent {
        fn fire_started(&self, started: CoreTurnStarted) {
            for listener in self.turn_started.borrow().iter() {
                (**listener)(started.clone());
            }
        }

        fn fire_ended(&self, ended: CoreTurnEnded) {
            for listener in self.turn_ended.borrow().iter() {
                (**listener)(ended.clone());
            }
        }
    }

    impl SessionRatingAgentHost for FakeAgent {
        fn event_dispatcher(&self) -> Option<Rc<RefCell<dyn SurveyEventDispatcher>>> {
            self.dispatcher.clone()
        }
        fn on_core_turn_lifecycle(
            &self,
            on_started: Rc<dyn Fn(CoreTurnStarted)>,
            on_ended: Rc<dyn Fn(CoreTurnEnded)>,
            _fallback_message: Rc<dyn Fn() -> Option<Value>>,
        ) -> Disposer {
            self.turn_started.borrow_mut().push(on_started);
            self.turn_ended.borrow_mut().push(on_ended);
            Box::new(|| {})
        }
        fn subscribe_tool_call_started(&self, listener: Rc<dyn Fn(ToolCallStartedEvent)>) -> Disposer {
            self.tool_started.borrow_mut().push(listener);
            Box::new(|| {})
        }
        fn subscribe_tool_result(&self, listener: Rc<dyn Fn(ToolResultEvent)>) -> Disposer {
            self.tool_result.borrow_mut().push(listener);
            Box::new(|| {})
        }
        fn subscribe_subagent_spawned(&self, listener: Rc<dyn Fn(SubagentSpawnedEvent)>) -> Disposer {
            self.subagent_spawned.borrow_mut().push(listener);
            Box::new(|| {})
        }
        fn subscribe_compaction_completed(&self, listener: Listener) -> Disposer {
            self.compaction.borrow_mut().push(listener);
            Box::new(|| {})
        }
        fn last_user_message(&self) -> Option<Value> {
            Some(json!({ "role": "user" }))
        }
        fn agent_context(&self) -> AgentContext {
            self.context.clone()
        }
        fn model_alias(&self) -> String {
            self.alias.clone()
        }
        fn effective_thinking_level(&self) -> String {
            self.thinking.clone()
        }
        fn permission_mode(&self) -> String {
            self.permission_mode.clone()
        }
        fn loop_running(&self) -> bool {
            self.running
        }
        fn compacting(&self) -> bool {
            self.compacting
        }
        fn session_total(&self) -> Option<TokenTotal> {
            self.total.clone()
        }
        fn context_tokens(&self) -> f64 {
            self.context_tokens
        }
        fn model_catalog_get(&self, _alias: &str) -> Result<ModelEntry, String> {
            self.catalog.clone()
        }
    }

    #[core::prelude::v1::test]
    fn read_environment_without_agent_is_empty() {
        let environment = read_environment("s1", None, 0.0, None);
        assert_eq!(environment.session_id, "s1");
        assert_eq!(environment.current_model, "");
        assert_eq!(environment.model, RatingModelRoute { model_id: None, base_url: None });
        assert_eq!(environment.cumulative_tokens, 0.0);
        assert_eq!(environment.context_tokens, 0.0);
        assert_eq!(environment.permission_mode, "");
        assert_eq!(environment.thinking_effort, "");
        assert!(!environment.busy);
        assert_eq!(environment.history_user_turn_count, None);
    }

    #[core::prelude::v1::test]
    fn read_environment_reads_agent_state_and_token_totals() {
        let agent = FakeAgent {
            alias: "kimi-k2".to_string(),
            total: Some(TokenTotal {
                input_other: 10.0,
                output: 5.0,
                input_cache_read: Some(3.0),
                input_cache_creation: None,
            }),
            context_tokens: 42.0,
            permission_mode: "auto".to_string(),
            thinking: "high".to_string(),
            running: true,
            catalog: Ok(ModelEntry { name: "kimi-k2".to_string(), base_url: Some("https://api.kimi.com/v1".to_string()) }),
            ..Default::default()
        };
        let agent_ref: &dyn SessionRatingAgentHost = &agent;
        let environment = read_environment("s1", Some(agent_ref), 2.0, Some(5.0));
        assert_eq!(environment.current_model, "kimi-k2");
        assert_eq!(environment.model.model_id.as_deref(), Some("kimi-k2"));
        assert_eq!(environment.model.base_url.as_deref(), Some("https://api.kimi.com/v1"));
        assert_eq!(environment.cumulative_tokens, 18.0);
        assert_eq!(environment.context_tokens, 42.0);
        assert_eq!(environment.permission_mode, "auto");
        assert_eq!(environment.thinking_effort, "high");
        assert!(environment.busy);
        assert_eq!(environment.history_user_turn_count, Some(3.0));

        let compacting = FakeAgent {
            running: false,
            compacting: true,
            total: Some(TokenTotal { input_other: 1.0, output: 2.0, input_cache_read: None, input_cache_creation: Some(4.0) }),
            ..Default::default()
        };
        let compacting_ref: &dyn SessionRatingAgentHost = &compacting;
        let environment = read_environment("s2", Some(compacting_ref), 0.0, None);
        assert!(environment.busy);
        assert_eq!(environment.cumulative_tokens, 7.0);
        assert_eq!(environment.history_user_turn_count, None);
    }

    #[core::prelude::v1::test]
    fn model_route_of_swallows_catalog_errors() {
        let ok = FakeAgent { catalog: Ok(ModelEntry { name: "m".into(), base_url: None }), ..Default::default() };
        assert_eq!(model_route_of(&ok, "m"), RatingModelRoute { model_id: Some("m".into()), base_url: None });
        let failing = FakeAgent::default();
        assert_eq!(model_route_of(&failing, "m"), RatingModelRoute { model_id: None, base_url: None });
    }

    // -------------------- fake session environment --------------------

    #[derive(Default)]
    struct FakeAgentLifecycle {
        handles: HashMap<String, String>,
        create_listeners: Rc<RefCell<Vec<Rc<dyn Fn(AgentScopeCreatedEvent)>>>>,
        close_listeners: Rc<RefCell<Vec<Rc<dyn Fn(AgentContext)>>>>,
    }

    impl AgentLifecycleHost for FakeAgentLifecycle {
        fn handle_of(&self, agent_id: &str) -> Option<String> {
            self.handles.get(agent_id).cloned()
        }
        fn on_did_create_scope(&self, listener: Rc<dyn Fn(AgentScopeCreatedEvent)>) -> Disposer {
            self.create_listeners.borrow_mut().push(listener.clone());
            let listeners = self.create_listeners.clone();
            Box::new(move || {
                let mut listeners = listeners.borrow_mut();
                if let Some(index) = listeners.iter().position(|candidate| Rc::ptr_eq(candidate, &listener)) {
                    listeners.remove(index);
                }
            })
        }
        fn on_did_close(&self, listener: Rc<dyn Fn(AgentContext)>) -> Disposer {
            self.close_listeners.borrow_mut().push(listener);
            Box::new(|| {})
        }
    }

    struct FakeEnvironment {
        env: HashMap<String, String>,
        home: String,
        setting: Value,
        region: String,
        token: Option<String>,
        sessions: Vec<SessionHandle>,
        will_create: RefCell<Vec<Rc<dyn Fn(WillCreateSessionEvent)>>>,
        did_create: RefCell<Vec<Rc<dyn Fn(CreatedSessionEvent)>>>,
        will_close: RefCell<Vec<Rc<dyn Fn(String)>>>,
        lifecycle: HashMap<String, Rc<FakeAgentLifecycle>>,
        agents: HashMap<(String, String), Rc<FakeAgent>>,
        meta: HashMap<String, SessionMeta>,
        disposed: Rc<Cell<usize>>,
    }

    impl Default for FakeEnvironment {
        fn default() -> Self {
            Self {
                env: HashMap::new(),
                home: String::new(),
                setting: Value::Null,
                region: String::new(),
                token: None,
                sessions: Vec::new(),
                will_create: RefCell::new(Vec::new()),
                did_create: RefCell::new(Vec::new()),
                will_close: RefCell::new(Vec::new()),
                lifecycle: HashMap::new(),
                agents: HashMap::new(),
                meta: HashMap::new(),
                disposed: Rc::new(Cell::new(0)),
            }
        }
    }

    impl SessionRatingHostEnvironment for FakeEnvironment {
        fn env(&self, name: &str) -> Option<String> {
            self.env.get(name).cloned()
        }
        fn home_dir(&self) -> String {
            self.home.clone()
        }
        fn setting(&self, _key: &str) -> Value {
            self.setting.clone()
        }
        fn region_source(&self) -> Arc<dyn Fn() -> String + Send + Sync> {
            let region = self.region.clone();
            Arc::new(move || region.clone())
        }
        fn region_async(&self) -> String {
            self.region.clone()
        }
        fn cached_access_token(&self) -> Option<String> {
            self.token.clone()
        }
        fn list_sessions(&self) -> Vec<SessionHandle> {
            self.sessions.clone()
        }
        fn on_will_create_session(
            &self,
            listener: Rc<dyn Fn(WillCreateSessionEvent)>,
        ) -> Option<Box<dyn SessionSubscription>> {
            self.will_create.borrow_mut().push(listener);
            let disposed = self.disposed.clone();
            Some(Box::new(move || disposed.set(disposed.get() + 1)))
        }
        fn on_did_create_session(
            &self,
            listener: Rc<dyn Fn(CreatedSessionEvent)>,
        ) -> Option<Box<dyn SessionSubscription>> {
            self.did_create.borrow_mut().push(listener);
            let disposed = self.disposed.clone();
            Some(Box::new(move || disposed.set(disposed.get() + 1)))
        }
        fn on_will_close_session(&self, listener: Rc<dyn Fn(String)>) -> Option<Box<dyn SessionSubscription>> {
            self.will_close.borrow_mut().push(listener);
            let disposed = self.disposed.clone();
            Some(Box::new(move || disposed.set(disposed.get() + 1)))
        }
        fn telemetry_tracker(&self, _session_id: &str) -> RatingTracker {
            Arc::new(|_: &str, _: &Value, _: &Value| {})
        }
        fn session_agent_lifecycle(&self, session_id: &str) -> Rc<dyn AgentLifecycleHost> {
            match self.lifecycle.get(session_id) {
                Some(lifecycle) => {
                    let dynamic: Rc<dyn AgentLifecycleHost> = lifecycle.clone();
                    dynamic
                }
                None => {
                    let empty: Rc<dyn AgentLifecycleHost> = Rc::new(FakeAgentLifecycle::default());
                    empty
                }
            }
        }
        fn read_session_meta(&self, session_id: &str) -> Option<SessionMeta> {
            self.meta.get(session_id).cloned()
        }
        fn agent(&self, session_id: &str, agent_id: &str) -> Option<Rc<dyn SessionRatingAgentHost>> {
            let agent = self.agents.get(&(session_id.to_string(), agent_id.to_string()))?;
            let dynamic: Rc<dyn SessionRatingAgentHost> = agent.clone();
            Some(dynamic)
        }
    }

    fn preview_host(environment: Rc<FakeEnvironment>) -> SessionRatingHost {
        let dynamic: Rc<dyn SessionRatingHostEnvironment> = environment;
        SessionRatingHost::new(dynamic, SessionRatingHostOptions { preview: Some(true), ..Default::default() })
    }

    #[core::prelude::v1::test]
    fn mounts_listed_sessions_and_routes_manager_lifecycle() {
        let environment = Rc::new(FakeEnvironment {
            home: "C:/home".into(),
            region: "mainland-cn".into(),
            sessions: vec![SessionHandle { id: "s1".into() }],
            ..Default::default()
        });
        let host = preview_host(environment.clone());
        assert_eq!(host.sessions_len(), 1);
        assert!(host.is_mounted("s1"));

        let scope_hook: Rc<RefCell<Option<ScopeCreatedHook>>> = Rc::new(RefCell::new(None));
        let dispose_hook: Rc<RefCell<Option<SessionDisposeHook>>> = Rc::new(RefCell::new(None));
        let listener = environment.will_create.borrow()[0].clone();
        listener(WillCreateSessionEvent {
            session_id: "s2".into(),
            on_did_create_scope: {
                let scope_hook = scope_hook.clone();
                Rc::new(move |hook| *scope_hook.borrow_mut() = Some(hook))
            },
            on_session_dispose: {
                let dispose_hook = dispose_hook.clone();
                Rc::new(move |hook| *dispose_hook.borrow_mut() = Some(hook))
            },
        });
        {
            let hook = scope_hook.borrow().as_ref().cloned().expect("scope hook");
            hook(SessionHandle { id: "s2".into() });
        }
        assert_eq!(host.sessions_len(), 2);
        {
            let hook = dispose_hook.borrow().as_ref().cloned().expect("dispose hook");
            hook();
        }
        assert_eq!(host.sessions_len(), 1);

        let created = environment.did_create.borrow()[0].clone();
        created(CreatedSessionEvent { session_id: "s1".into(), source: "reclaimed".into() });
        assert!(host.is_mounted("s1"));

        let closing = environment.will_close.borrow()[0].clone();
        closing("s1".to_string());
        assert_eq!(host.sessions_len(), 0);

        host.dispose();
        assert_eq!(environment.disposed.get(), 3);
        assert_eq!(host.sessions_len(), 0);
    }

    #[core::prelude::v1::test]
    fn user_turns_drive_the_mount_and_consume_the_evaluation_slot() {
        let agent = Rc::new(FakeAgent {
            alias: "kimi-k2".into(),
            catalog: Ok(ModelEntry { name: "kimi-k2".into(), base_url: Some("https://api.kimi.com/v1".into()) }),
            ..Default::default()
        });
        let lifecycle = Rc::new(FakeAgentLifecycle {
            handles: HashMap::from([("main".to_string(), "main".to_string())]),
            ..Default::default()
        });
        let environment = Rc::new(FakeEnvironment {
            home: "C:/home".into(),
            sessions: vec![SessionHandle { id: "s1".into() }],
            lifecycle: HashMap::from([("s1".to_string(), lifecycle)]),
            agents: HashMap::from([(("s1".to_string(), "main".to_string()), agent.clone())]),
            ..Default::default()
        });
        let host = preview_host(environment);

        assert!(host.evaluate("s1").is_none());
        agent.fire_started(CoreTurnStarted { origin: Some(json!({ "kind": "user" })) });
        agent.fire_ended(CoreTurnEnded {
            committed: Some(TurnEndedEnvelope { trace_id: Some("trace-1".into()), request_id: None }),
        });
        let offer = host.evaluate("s1").expect("preview offer");
        assert_eq!(offer.survey, SurveyKind::Session);
        // The single evaluation slot is consumed.
        assert!(host.evaluate("s1").is_none());
        host.dispose();
    }

    #[core::prelude::v1::test]
    fn attaches_existing_main_agent_and_detaches_on_close() {
        let lifecycle = Rc::new(FakeAgentLifecycle {
            handles: HashMap::from([("main".to_string(), "main".to_string())]),
            ..Default::default()
        });
        let agent = Rc::new(FakeAgent::default());
        let environment = Rc::new(FakeEnvironment {
            home: "C:/home".into(),
            sessions: vec![SessionHandle { id: "s1".into() }],
            lifecycle: HashMap::from([("s1".to_string(), lifecycle.clone())]),
            agents: HashMap::from([(("s1".to_string(), "main".to_string()), agent.clone())]),
            ..Default::default()
        });
        let host = preview_host(environment);
        assert_eq!(agent.turn_started.borrow().len(), 1);
        assert_eq!(agent.tool_started.borrow().len(), 1);

        // A newly created main agent is re-attached; other agents are ignored.
        for listener in lifecycle.create_listeners.borrow().iter() {
            listener(AgentScopeCreatedEvent {
                context: AgentContext { agent_id: "sub".into(), generation: 1.0 },
                handle: "sub".into(),
            });
            listener(AgentScopeCreatedEvent {
                context: AgentContext { agent_id: "main".into(), generation: 2.0 },
                handle: "main".into(),
            });
        }
        assert_eq!(agent.turn_started.borrow().len(), 2);

        for listener in lifecycle.close_listeners.borrow().iter() {
            listener(AgentContext { agent_id: "sub".into(), generation: 1.0 });
            listener(AgentContext { agent_id: "main".into(), generation: 2.0 });
        }
        assert!(host.is_mounted("s1"));
        host.dispose();
    }

    #[core::prelude::v1::test]
    fn when_ready_recovers_a_reclaimed_session_with_survey_history() {
        let dispatcher = Rc::new(RefCell::new(FakeDispatcher::default()));
        let agent = Rc::new(FakeAgent { dispatcher: Some(dispatcher.clone()), ..Default::default() });
        let lifecycle = Rc::new(FakeAgentLifecycle {
            handles: HashMap::from([("main".to_string(), "main".to_string())]),
            ..Default::default()
        });
        let environment = Rc::new(FakeEnvironment {
            home: "C:/home".into(),
            sessions: vec![SessionHandle { id: "s1".into() }],
            lifecycle: HashMap::from([("s1".to_string(), lifecycle)]),
            agents: HashMap::from([(("s1".to_string(), "main".to_string()), agent)]),
            ..Default::default()
        });
        let host = preview_host(environment.clone());

        let participant = dispatcher
            .borrow()
            .participant
            .borrow()
            .as_ref()
            .cloned()
            .expect("survey participant attached");
        participant.apply(&json!({ "type": "turn.prompt", "origin": { "kind": "user" }, "time": 5.0 }));
        participant.apply(&json!({ "type": "turn.ended", "traceId": "t1", "time": 6.0 }));
        dispatcher.borrow_mut().phase = "ready".into();

        // recover is false until a reclaimed created event arrives.
        host.when_ready("s1");
        assert!(host.evaluate("s1").is_none());

        let created = environment.did_create.borrow()[0].clone();
        created(CreatedSessionEvent { session_id: "s1".into(), source: "reclaimed".into() });
        host.when_ready("s1");
        let offer = host.evaluate("s1").expect("recovered offer");
        assert_eq!(offer.survey, SurveyKind::Session);
    }
}
