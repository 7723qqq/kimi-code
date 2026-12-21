use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::packages::product::src::session_rating::common::gates::{
    evaluate_survey_gate, LongContextArmGateInput, SessionArmGateInput, SharedArmGateInput, SurveyGateInput,
};
use crate::packages::product::src::session_rating::common::survey_popup_config::{
    resolve_survey_popup_config, SurveyPopupConfig, SurveyPopupPayload,
};
use crate::packages::product::src::session_rating::common::types::{RatingOffer, SurveyAppearance, SurveyKind};
use crate::packages::product::src::session_rating::node::cooldown_store::RatingCooldownStore;
use crate::packages::product::src::session_rating::node::event_properties::{
    build_survey_event_properties, survey_event_name_for, SurveyEventCoreFields, SurveyEventEnvironmentFields,
};
use crate::packages::product::src::session_rating::node::kfc::{kfc_model_id_of, RatingModelRoute};
use crate::packages::product::src::session_rating::node::ledger::{
    RatingRegistration, RatingTracker, SessionRatingLedger,
};
use crate::packages::product::src::session_rating::node::survey_popup_config_feed::SurveyPopupConfigFeed;
use crate::packages::product::src::session_rating::node::survey_turns::{is_survey_turn_origin, SurveyTurnRecovery};

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/engine.ts";
pub const TS_LINES: usize = 389;

pub const SESSION_RATING_IDLE_MS: f64 = 2000.0;
pub const SESSION_INIT_PARENT_TOOL_CALL_ID: &str = "generate-agents-md";
pub const TOWER_WORKER_PROFILE_NAME: &str = "tower-worker";

#[derive(Clone, Debug, PartialEq)]
pub enum SessionFact {
    TurnStarted { origin: Option<Value> },
    TurnEnded { trace_id: Option<String> },
    ToolCallStarted { tool_call_id: String, tool_name: String },
    ToolCallEnded { tool_call_id: String },
    SubagentSpawned { parent_tool_call_id: Option<String>, swarm_index: Option<f64>, model: Option<String> },
    CompactionCompleted,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ResumedAgentSeed {
    pub r#type: String,
    pub profile_name: Option<String>,
    pub swarm_item: Option<String>,
    pub session_init: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RatingEnvironment {
    pub session_id: String,
    pub current_model: String,
    pub model: RatingModelRoute,
    pub cumulative_tokens: f64,
    pub context_tokens: f64,
    pub permission_mode: String,
    pub thinking_effort: String,
    pub busy: bool,
    pub telemetry_disabled: bool,
    pub rating_disabled: bool,
    pub history_user_turn_count: Option<f64>,
    pub resumed_agents: Option<HashMap<String, ResumedAgentSeed>>,
}

pub trait RatingConfigFeed {
    fn ready_for_evaluation(&mut self) -> bool;
    fn payload(&mut self) -> SurveyPopupPayload;
}

impl RatingConfigFeed for SurveyPopupConfigFeed {
    fn ready_for_evaluation(&mut self) -> bool {
        SurveyPopupConfigFeed::ready_for_evaluation(self)
    }

    fn payload(&mut self) -> SurveyPopupPayload {
        SurveyPopupConfigFeed::payload(self)
    }
}

pub struct SessionRatingDeps {
    pub environment: Box<dyn FnMut() -> RatingEnvironment>,
    pub config: Box<dyn RatingConfigFeed>,
    pub cooldown: Box<dyn RatingCooldownStore>,
    pub ledger: SessionRatingLedger,
    pub track: RatingTracker,
    pub now: Option<Box<dyn FnMut() -> f64>>,
    pub wall_now: Option<Box<dyn FnMut() -> f64>>,
    pub random: Option<Box<dyn FnMut() -> f64>>,
    pub appearance_id: Option<Box<dyn FnMut() -> String>>,
}

pub trait SessionRatingMount {
    fn observe(&mut self, fact: SessionFact);
    fn recover(&mut self, recovery: SurveyTurnRecovery);
    fn evaluate(&mut self) -> Option<RatingOffer>;
    fn end(&mut self);
}

fn record_model(models: &mut Vec<String>, model: Option<&str>) {
    let Some(model) = model else { return };
    if model.is_empty() {
        return;
    }
    if !models.iter().any(|item| item == model) {
        models.push(model.to_string());
    }
}

fn join_models(models: &[String]) -> Option<String> {
    if models.is_empty() {
        return None;
    }
    let mut sorted = models.to_vec();
    sorted.sort();
    Some(sorted.join(","))
}

fn resumed_subagent_count(agents: Option<&HashMap<String, ResumedAgentSeed>>) -> f64 {
    let Some(agents) = agents else { return 0.0 };
    agents
        .values()
        .filter(|agent| {
            agent.r#type == "sub"
                && agent.swarm_item.is_none()
                && agent.session_init.is_none()
                && agent.profile_name.as_deref() != Some(TOWER_WORKER_PROFILE_NAME)
        })
        .count() as f64
}

fn default_performance_now() -> f64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn default_wall_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn default_random() -> f64 {
    let mut bytes = [0u8; 8];
    if getrandom::fill(&mut bytes).is_ok() {
        let value = u64::from_le_bytes(bytes);
        (value as f64) / (u64::MAX as f64)
    } else {
        0.5
    }
}

fn default_uuid() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7], bytes[8], bytes[9],
        bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

fn next_mount_id() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("session-rating-mount-{}", NEXT.fetch_add(1, Ordering::SeqCst))
}

pub struct SessionRatingMountImpl {
    mount_id: String,
    deps: SessionRatingDeps,
    draw_random: Rc<RefCell<Box<dyn FnMut() -> f64>>>,
    ended: bool,
    mounted_at: f64,
    current_turn_user_origin: Option<bool>,
    turn_in_progress: bool,
    evaluation_pending: bool,
    pending_trace_id: Option<String>,
    idle_since: Option<f64>,
    user_turns_since_mount: f64,
    recovered_user_turns: f64,
    last_shown_at: Option<f64>,
    user_turns_at_last_shown: Option<f64>,
    appearance_count: i64,
    global_last_shown_at: Option<f64>,
    long_context_roll_consumed_models: Vec<Option<String>>,
    long_context_shown_this_mount: bool,
    sticky_sample: Option<(f64, f64)>,
    tool_call_count: f64,
    compaction_count: f64,
    subagents_spawned: f64,
    subagent_models: Vec<String>,
    swarm_run_count: f64,
    swarm_models: Vec<String>,
    tool_call_families: Vec<(String, String)>,
}

impl SessionRatingMountImpl {
    fn new(mut deps: SessionRatingDeps) -> Self {
        let raw_random = deps.random.take().unwrap_or_else(|| Box::new(default_random));
        let mut mount = Self {
            mount_id: next_mount_id(),
            deps,
            draw_random: Rc::new(RefCell::new(raw_random)),
            ended: false,
            mounted_at: 0.0,
            current_turn_user_origin: None,
            turn_in_progress: false,
            evaluation_pending: false,
            pending_trace_id: None,
            idle_since: None,
            user_turns_since_mount: 0.0,
            recovered_user_turns: 0.0,
            last_shown_at: None,
            user_turns_at_last_shown: None,
            appearance_count: 0,
            global_last_shown_at: None,
            long_context_roll_consumed_models: Vec::new(),
            long_context_shown_this_mount: false,
            sticky_sample: None,
            tool_call_count: 0.0,
            compaction_count: 0.0,
            subagents_spawned: 0.0,
            subagent_models: Vec::new(),
            swarm_run_count: 0.0,
            swarm_models: Vec::new(),
            tool_call_families: Vec::new(),
        };
        mount.mounted_at = mount.now();
        mount
    }

    pub fn observe(&mut self, fact: SessionFact) {
        if self.ended {
            return;
        }
        match fact {
            SessionFact::TurnStarted { origin } => {
                self.turn_started(is_survey_turn_origin(origin.as_ref()) == Some(true));
            }
            SessionFact::TurnEnded { trace_id } => self.turn_ended(trace_id),
            SessionFact::ToolCallStarted { tool_call_id, tool_name } => {
                self.tool_call_count += 1.0;
                if let Some((_, existing)) = self
                    .tool_call_families
                    .iter_mut()
                    .find(|(id, _)| id == &tool_call_id)
                {
                    *existing = tool_name.clone();
                } else {
                    self.tool_call_families.push((tool_call_id, tool_name.clone()));
                }
                if tool_name == "AgentSwarm" {
                    self.swarm_run_count += 1.0;
                }
            }
            SessionFact::ToolCallEnded { tool_call_id } => {
                if let Some(index) = self
                    .tool_call_families
                    .iter()
                    .position(|(id, _)| id == &tool_call_id)
                {
                    self.tool_call_families.remove(index);
                }
            }
            SessionFact::SubagentSpawned { parent_tool_call_id, swarm_index, model } => {
                self.subagent_spawned(parent_tool_call_id, swarm_index, model);
            }
            SessionFact::CompactionCompleted => {
                self.compaction_count += 1.0;
            }
        }
    }

    pub fn recover(&mut self, recovery: SurveyTurnRecovery) {
        if self.ended
            || self.turn_in_progress
            || self.evaluation_pending
            || self.user_turns_since_mount > 0.0
        {
            return;
        }
        self.recovered_user_turns = recovery.user_turn_count;
        self.user_turns_since_mount = recovery.user_turn_count;
        if let Some(first_prompt_at) = recovery.first_prompt_at {
            let wall_delta = (self.wall_now() - first_prompt_at).max(0.0);
            self.mounted_at = self.now() - wall_delta;
        }
        if is_survey_turn_origin(Some(&recovery.origin)) != Some(true) {
            return;
        }
        self.evaluation_pending = true;
        self.pending_trace_id = recovery.trace_id;
        self.idle_since = match recovery.ended_at {
            None => Some(self.now()),
            Some(ended_at) => {
                let wall_delta = (self.wall_now() - ended_at).max(0.0);
                Some(self.now() - wall_delta)
            }
        };
    }

    pub fn evaluate(&mut self) -> Option<RatingOffer> {
        if self.ended || !self.evaluation_pending || self.turn_in_progress {
            return None;
        }
        if !self.deps.config.ready_for_evaluation() {
            return None;
        }
        self.evaluation_pending = false;
        let persisted = self.deps.cooldown.read();
        if let Some(persisted) = persisted {
            self.global_last_shown_at = Some(persisted.max(self.global_last_shown_at.unwrap_or(0.0)));
        }
        let environment = (self.deps.environment)();
        let kfc_model_id = kfc_model_id_of(&environment.model);
        let payload = self.deps.config.payload();
        let config = resolve_survey_popup_config(&payload, kfc_model_id.as_deref());
        let (session, long_context) = self.gate_inputs(&environment, kfc_model_id.as_deref());
        let mut inputs = SurveyGateInput { session, long_context, config: config.clone() };
        let verdict = evaluate_survey_gate(&mut inputs);
        if verdict.long_context_roll_consumed == Some(true)
            && !self
                .long_context_roll_consumed_models
                .iter()
                .any(|item| item == &kfc_model_id)
        {
            self.long_context_roll_consumed_models.push(kfc_model_id.clone());
        }
        if verdict.show {
            let survey = verdict.survey?;
            return Some(self.open(survey, &config, &environment, kfc_model_id.as_deref()));
        }
        None
    }

    pub fn end(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        self.deps.ledger.detach(&self.mount_id);
    }

    fn turn_started(&mut self, user_origin: bool) {
        if self.slot_elapsed() {
            self.evaluation_pending = false;
        }
        self.current_turn_user_origin = Some(user_origin);
        self.turn_in_progress = true;
        self.idle_since = None;
        if !user_origin {
            return;
        }
        self.user_turns_since_mount += 1.0;
        self.evaluation_pending = false;
        self.pending_trace_id = None;
    }

    fn turn_ended(&mut self, trace_id: Option<String>) {
        if self.current_turn_user_origin == Some(true) {
            self.evaluation_pending = true;
            self.pending_trace_id = trace_id;
        }
        self.current_turn_user_origin = None;
        self.turn_in_progress = false;
        if self.evaluation_pending {
            self.idle_since = Some(self.now());
        }
    }

    fn subagent_spawned(&mut self, parent_tool_call_id: Option<String>, swarm_index: Option<f64>, model: Option<String>) {
        if parent_tool_call_id.as_deref() == Some(SESSION_INIT_PARENT_TOOL_CALL_ID) {
            return;
        }
        let tool_name = parent_tool_call_id
            .as_ref()
            .and_then(|id| self.tool_call_families.iter().find(|(item, _)| item == id))
            .map(|(_, name)| name.clone());
        if tool_name.as_deref() == Some("Agent") {
            self.subagents_spawned += 1.0;
            record_model(&mut self.subagent_models, model.as_deref());
            return;
        }
        if tool_name.as_deref() == Some("AgentSwarm") {
            record_model(&mut self.swarm_models, model.as_deref());
            return;
        }
        if tool_name.is_some() {
            return;
        }
        if swarm_index.is_some() {
            record_model(&mut self.swarm_models, model.as_deref());
            return;
        }
        self.subagents_spawned += 1.0;
        record_model(&mut self.subagent_models, model.as_deref());
    }

    fn slot_elapsed(&mut self) -> bool {
        self.evaluation_pending
            && self
                .idle_since
                .map(|idle| self.now() - idle >= SESSION_RATING_IDLE_MS)
                .unwrap_or(false)
    }

    fn gate_inputs(
        &mut self,
        environment: &RatingEnvironment,
        kfc_model_id: Option<&str>,
    ) -> (SessionArmGateInput, LongContextArmGateInput) {
        let now = self.now();
        let wall_now = self.wall_now();
        let shared = SharedArmGateInput {
            turn_in_progress: self.turn_in_progress || environment.busy,
            feedback_survey_disabled: environment.rating_disabled,
            telemetry_disabled: environment.telemetry_disabled,
            kfc_model_id: kfc_model_id.map(str::to_string),
        };
        let ms_since_global_last_shown = self.global_last_shown_at.map(|shown| wall_now - shown);
        let sample = self.current_sample();
        let consumed = self
            .long_context_roll_consumed_models
            .iter()
            .any(|item| item.as_deref() == kfc_model_id);
        let random = self.draw_random.clone();
        let session = SessionArmGateInput {
            shared: shared.clone(),
            mounted_for_ms: now - self.mounted_at,
            user_turns_since_mount: self.user_turns_since_mount,
            ms_since_last_shown: self.last_shown_at.map(|shown| now - shown),
            user_turns_since_last_shown: self
                .user_turns_at_last_shown
                .map(|shown| self.user_turns_since_mount - shown),
            sample,
            ms_since_global_last_shown,
        };
        let long_context = LongContextArmGateInput {
            shared,
            cumulative_tokens: Some(environment.cumulative_tokens),
            virtual_context_tokens: environment.context_tokens,
            mount_roll_consumed: consumed,
            mount_survey_shown: self.long_context_shown_this_mount,
            ms_since_global_last_shown,
            draw_mount_roll: Box::new(move || (random.borrow_mut())()),
        };
        (session, long_context)
    }

    fn current_sample(&mut self) -> f64 {
        if self.sticky_sample.map(|(turn_count, _)| turn_count) != Some(self.user_turns_since_mount) {
            let value = self.random();
            self.sticky_sample = Some((self.user_turns_since_mount, value));
        }
        self.sticky_sample.map(|(_, value)| value).unwrap_or(0.0)
    }

    fn open(
        &mut self,
        survey: SurveyKind,
        config: &SurveyPopupConfig,
        environment: &RatingEnvironment,
        kfc_model_id: Option<&str>,
    ) -> RatingOffer {
        self.appearance_count += 1;
        let appearance = SurveyAppearance {
            survey,
            appearance_id: self.next_appearance_id(),
            appearance_index: self.appearance_count,
        };
        let fields = self.environment_fields(environment, kfc_model_id);
        let properties = build_survey_event_properties(
            &SurveyEventCoreFields {
                event_type: crate::packages::product::src::session_rating::common::types::SurveyEventType::Appeared,
                appearance_id: appearance.appearance_id.clone(),
                appearance_index: appearance.appearance_index as f64,
                response: None,
            },
            &fields,
            config,
        );
        self.deps.ledger.register(RatingRegistration {
            mount: self.mount_id.clone(),
            event: survey_event_name_for(survey).as_str().to_string(),
            properties: Value::Object(properties.to_json_map()),
            context: json!({ "sessionId": environment.session_id.clone() }),
            track: self.deps.track.clone(),
        });
        self.pending_trace_id = None;
        self.last_shown_at = Some(self.now());
        self.user_turns_at_last_shown = Some(self.user_turns_since_mount);
        if survey == SurveyKind::LongContext {
            self.long_context_shown_this_mount = true;
        }
        let wall_time = self.wall_now();
        self.global_last_shown_at = Some(wall_time);
        let cooldown = &self.deps.cooldown;
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cooldown.write(wall_time)));
        RatingOffer { appearance_id: appearance.appearance_id, survey }
    }

    fn environment_fields(&self, environment: &RatingEnvironment, kfc_model_id: Option<&str>) -> SurveyEventEnvironmentFields {
        SurveyEventEnvironmentFields {
            current_model: environment.current_model.clone(),
            kfc_model_id: kfc_model_id.map(str::to_string),
            kfc_trace_id: if kfc_model_id.is_some() { self.pending_trace_id.clone() } else { None },
            user_turn_count: environment
                .history_user_turn_count
                .map(|count| count + self.user_turns_since_mount - self.recovered_user_turns),
            cumulative_tokens: Some(environment.cumulative_tokens),
            virtual_context_tokens: environment.context_tokens,
            tool_call_count: self.tool_call_count,
            compaction_count: self.compaction_count,
            permission_mode: environment.permission_mode.clone(),
            thinking_effort: environment.thinking_effort.clone(),
            subagent_count: resumed_subagent_count(environment.resumed_agents.as_ref()) + self.subagents_spawned,
            subagent_models: join_models(&self.subagent_models),
            swarm_run_count: self.swarm_run_count,
            swarm_models: join_models(&self.swarm_models),
        }
    }

    fn next_appearance_id(&mut self) -> String {
        match self.deps.appearance_id.as_mut() {
            Some(generate) => generate(),
            None => default_uuid(),
        }
    }

    fn now(&mut self) -> f64 {
        match self.deps.now.as_mut() {
            Some(now) => now(),
            None => default_performance_now(),
        }
    }

    fn wall_now(&mut self) -> f64 {
        match self.deps.wall_now.as_mut() {
            Some(wall_now) => wall_now(),
            None => default_wall_now(),
        }
    }

    fn random(&self) -> f64 {
        (self.draw_random.borrow_mut())()
    }
}

impl SessionRatingMount for SessionRatingMountImpl {
    fn observe(&mut self, fact: SessionFact) {
        SessionRatingMountImpl::observe(self, fact);
    }

    fn recover(&mut self, recovery: SurveyTurnRecovery) {
        SessionRatingMountImpl::recover(self, recovery);
    }

    fn evaluate(&mut self) -> Option<RatingOffer> {
        SessionRatingMountImpl::evaluate(self)
    }

    fn end(&mut self) {
        SessionRatingMountImpl::end(self);
    }
}

pub fn mount_session_rating(deps: SessionRatingDeps) -> SessionRatingMountImpl {
    SessionRatingMountImpl::new(deps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_payload;
    use std::sync::Mutex;

    struct AlwaysReadyConfig {
        payload: SurveyPopupPayload,
    }

    impl RatingConfigFeed for AlwaysReadyConfig {
        fn ready_for_evaluation(&mut self) -> bool {
            true
        }

        fn payload(&mut self) -> SurveyPopupPayload {
            self.payload.clone()
        }
    }

    #[derive(Default)]
    struct MemoryCooldown {
        value: Cell<Option<f64>>,
        writes: RefCell<Vec<f64>>,
    }

    impl RatingCooldownStore for MemoryCooldown {
        fn read(&self) -> Option<f64> {
            self.value.get()
        }

        fn write(&self, last_shown_time: f64) {
            self.value.set(Some(last_shown_time));
            self.writes.borrow_mut().push(last_shown_time);
        }
    }

    fn environment() -> RatingEnvironment {
        RatingEnvironment {
            session_id: "session-1".to_string(),
            current_model: "kimi-k2".to_string(),
            model: RatingModelRoute {
                model_id: Some("kimi-k2".to_string()),
                base_url: Some("https://api.kimi.com/v1".to_string()),
            },
            cumulative_tokens: 120.0,
            context_tokens: 40.0,
            permission_mode: "auto".to_string(),
            thinking_effort: "high".to_string(),
            busy: false,
            telemetry_disabled: false,
            rating_disabled: false,
            history_user_turn_count: Some(2.0),
            resumed_agents: None,
        }
    }

    #[core::prelude::v1::test]
    fn observes_turns_evaluates_and_reports_appearance() {
        let clock = Rc::new(Cell::new(1000.0));
        let now_clock = clock.clone();
        let wall_clock = Rc::new(Cell::new(1_700_000_000_000.0));
        let wall_for_closure = wall_clock.clone();
        let mut payload = default_survey_popup_payload();
        payload.config.probability = 1.0;
        payload.config.on_for_models = vec!["*".to_string()];
        payload.config.min_time_before_feedback_ms = 0.0;
        payload.config.min_user_turns_before_feedback = 0;
        payload.config.min_time_between_feedback_ms = 0.0;
        payload.config.min_user_turns_between_feedback = 0;
        payload.config.min_time_between_global_feedback_ms = 0.0;
        payload.config.long_context_survey_threshold = 0.0;
        let cooldown = MemoryCooldown::default();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let recorded_log = recorded.clone();
        let track: RatingTracker = Arc::new(move |event, properties, context| {
            recorded_log
                .lock()
                .unwrap()
                .push((event.to_string(), properties.clone(), context.clone()));
        });
        let env = environment();
        let mut deps = SessionRatingDeps {
            environment: Box::new(move || env.clone()),
            config: Box::new(AlwaysReadyConfig { payload }),
            cooldown: Box::new(cooldown),
            ledger: SessionRatingLedger::new(|| false, None),
            track,
            now: Some(Box::new(move || now_clock.get())),
            wall_now: Some(Box::new(move || wall_for_closure.get())),
            random: Some(Box::new(|| 0.0)),
            appearance_id: Some(Box::new(|| "appearance-1".to_string())),
        };
        let _ = &mut deps;
        let mut mount = mount_session_rating(deps);
        mount.observe(SessionFact::TurnStarted { origin: Some(json!({"kind": "user"})) });
        mount.observe(SessionFact::ToolCallStarted {
            tool_call_id: "call-1".to_string(),
            tool_name: "Agent".to_string(),
        });
        mount.observe(SessionFact::SubagentSpawned {
            parent_tool_call_id: Some("call-1".to_string()),
            swarm_index: None,
            model: Some("kimi-k2".to_string()),
        });
        mount.observe(SessionFact::TurnEnded { trace_id: Some("trace-1".to_string()) });
        clock.set(1050.0);
        let offer = mount.evaluate().unwrap();
        assert_eq!(offer.appearance_id, "appearance-1");
        assert_eq!(offer.survey, SurveyKind::Session);
        let ledger_entries = &mut mount.deps.ledger;
        ledger_entries.report(
            "session-1",
            &json!({"appearanceId": "appearance-1", "type": "shown"}),
        );
        assert_eq!(recorded.lock().unwrap().len(), 1);
        assert_eq!(recorded.lock().unwrap()[0].0, "feedback_survey");
        assert_eq!(recorded.lock().unwrap()[0].1["event_type"], "appeared");
        assert_eq!(recorded.lock().unwrap()[0].1["subagent_count"], 1.0);
        mount.end();
        mount.end();
    }

    #[core::prelude::v1::test]
    fn recover_and_non_user_turns_do_not_trigger_survey() {
        let clock = Rc::new(Cell::new(1000.0));
        let now_clock = clock.clone();
        let wall_clock = Rc::new(Cell::new(1_700_000_000_000.0));
        let wall_for_closure = wall_clock.clone();
        let cooldown = MemoryCooldown::default();
        let track: RatingTracker = Arc::new(|_, _, _| {});
        let env = environment();
        let mut payload = default_survey_popup_payload();
        payload.config.probability = 1.0;
        payload.config.on_for_models = vec!["*".to_string()];
        payload.config.min_time_before_feedback_ms = 0.0;
        payload.config.min_user_turns_before_feedback = 0;
        payload.config.min_time_between_feedback_ms = 0.0;
        payload.config.min_user_turns_between_feedback = 0;
        payload.config.min_time_between_global_feedback_ms = 0.0;
        payload.config.long_context_survey_threshold = 0.0;
        let deps = SessionRatingDeps {
            environment: Box::new(move || env.clone()),
            config: Box::new(AlwaysReadyConfig { payload }),
            cooldown: Box::new(cooldown),
            ledger: SessionRatingLedger::new(|| false, None),
            track,
            now: Some(Box::new(move || now_clock.get())),
            wall_now: Some(Box::new(move || wall_for_closure.get())),
            random: Some(Box::new(|| 0.0)),
            appearance_id: None,
        };
        let mut mount = mount_session_rating(deps);
        mount.recover(SurveyTurnRecovery {
            user_turn_count: 3.0,
            first_prompt_at: Some(1_699_999_999_000.0),
            origin: json!({"kind": "user"}),
            trace_id: Some("trace-2".to_string()),
            ended_at: None,
        });
        let offer = mount.evaluate().unwrap();
        assert_eq!(offer.survey, SurveyKind::Session);
        // A non-user turn never enables evaluation after consumption.
        mount.observe(SessionFact::TurnStarted { origin: Some(json!({"kind": "cron_job"})) });
        mount.observe(SessionFact::TurnEnded { trace_id: None });
        assert!(mount.evaluate().is_none());
    }
}