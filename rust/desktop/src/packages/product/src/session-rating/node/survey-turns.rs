//! Port of `packages/product/src/session-rating/node/survey-turns.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::Value;

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/survey-turns.ts";
pub const TS_LINES: usize = 209;

pub const TS_FUNCTIONS: &[&str] = &["mountSurveyTurnCounter", "isSurveyTurnOrigin"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SurveyTurnRecovery", "interface"),
    ("MountedSurveyTurnCounter", "interface"),
    ("mountSurveyTurnCounter", "function"),
    ("isSurveyTurnOrigin", "function"),
];

pub const SURVEY_TURN_EVENTS: &[&str] = &["turn.prompt", "turn.ended", "context.append_message"];

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyEvaluation {
    pub origin: Value,
    pub trace_id: Option<String>,
    pub ended_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyTurnHistory {
    pub count: f64,
    pub reliable: bool,
    pub first_prompt: f64,
    pub first_user_message: f64,
    pub first_prompt_at: Option<f64>,
    pub current_origin: Option<Value>,
    pub evaluation: Option<SurveyEvaluation>,
}

impl Default for SurveyTurnHistory {
    fn default() -> Self {
        Self {
            count: 0.0,
            reliable: true,
            first_prompt: f64::INFINITY,
            first_user_message: f64::INFINITY,
            first_prompt_at: None,
            current_origin: None,
            evaluation: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SurveyTurnRecovery {
    pub user_turn_count: f64,
    pub first_prompt_at: Option<f64>,
    pub origin: Value,
    pub trace_id: Option<String>,
    pub ended_at: Option<f64>,
}

fn count_of(history: &SurveyTurnHistory) -> Option<f64> {
    if history.reliable && history.first_user_message >= history.first_prompt {
        Some(history.count)
    } else {
        None
    }
}

/// `isSurveyTurnOrigin(origin): boolean | undefined`.
pub fn is_survey_turn_origin(origin: Option<&Value>) -> Option<bool> {
    let Some(Value::Object(object)) = origin else { return None; };
    let kind = object.get("kind")?;
    let Some(kind) = kind.as_str() else { return None; };
    match kind {
        "user" => Some(true),
        "skill_activation" | "plugin_command" => match object.get("trigger").and_then(Value::as_str) {
            Some(trigger) => Some(trigger == "user-slash"),
            None => None,
        },
        "shell_command" => match object.get("phase").and_then(Value::as_str) {
            Some(phase) => Some(phase == "input"),
            None => None,
        },
        "cron_job" | "cron_missed" | "system_trigger" | "task" | "background_task"
        | "hook_result" | "compaction_summary" | "injection" | "retry" => Some(false),
        _ => None,
    }
}

fn observe_history(history: &SurveyTurnHistory, record: &Value, position: f64) -> SurveyTurnHistory {
    let record_object = match record {
        Value::Object(object) => object,
        Value::Array(_) => return history.clone(),
        _ => {
            let mut next = history.clone();
            next.reliable = false;
            return next;
        }
    };
    let Some(record_type) = record_object.get("type") else {
        return history.clone();
    };
    let record_type = record_type.as_str();
    let time = record_object.get("time").and_then(Value::as_f64);
    if record_type == Some("turn.prompt") {
        let origin = record_object.get("origin").filter(|value| !value.is_null());
        let origin_value = record_object.get("origin").cloned();
        let counted = is_survey_turn_origin(origin);
        let mut next = history.clone();
        if counted == Some(true) {
            next.count += 1.0;
        }
        next.reliable = history.reliable && counted.is_some();
        next.first_prompt = history.first_prompt.min(position);
        next.first_prompt_at = history.first_prompt_at.or(time);
        next.current_origin = origin_value;
        next.evaluation = None;
        return next;
    }
    if record_type == Some("turn.ended") {
        let origin = history.current_origin.clone();
        let mut next = history.clone();
        next.current_origin = None;
        next.evaluation = if is_survey_turn_origin(origin.as_ref()) == Some(true) {
            Some(SurveyEvaluation {
                origin: origin.unwrap_or(Value::Null),
                trace_id: record_object.get("traceId").and_then(Value::as_str).map(str::to_string),
                ended_at: time,
            })
        } else {
            None
        };
        return next;
    }
    if record_type == Some("context.append_message") {
        let Some(message) = record_object.get("message") else {
            return history.clone();
        };
        let Some(message_object) = message.as_object() else {
            return history.clone();
        };
        if message_object.get("role").and_then(Value::as_str) != Some("user") {
            return history.clone();
        }
        let origin = message_object.get("origin");
        let qualifies = match origin {
            None => true,
            Some(Value::Null) => true,
            Some(Value::Object(origin_object)) => {
                origin_object.contains_key("kind")
                    && origin_object.get("kind").and_then(Value::as_str) != Some("shell_command")
                    && is_survey_turn_origin(Some(origin.unwrap())) == Some(true)
            }
            Some(_) => false,
        };
        if qualifies {
            let mut next = history.clone();
            next.first_user_message = history.first_user_message.min(position);
            return next;
        }
    }
    history.clone()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurveyTurnState {
    pub history: SurveyTurnHistory,
    pub position: f64,
}

impl SurveyTurnState {
    pub fn initial() -> Self {
        Self { history: SurveyTurnHistory::default(), position: 0.0 }
    }
}

/// Minimal durable participant contract mirroring `DurableAgentRuntimeParticipant<State>`.
pub trait SurveyParticipantContract {
    fn id(&self) -> &str;
    fn events(&self) -> &[&'static str];
    fn undoable(&self) -> bool;
    fn get_state(&self) -> SurveyTurnState;
    fn commit(&self, next: SurveyTurnState);
    fn transition(&self, current: SurveyTurnState, event: &Value) -> SurveyTurnState;
}

/// `DurableAgentRuntimeParticipant<typeof state>` for survey turns.
#[derive(Clone)]
pub struct SurveyTurnParticipant {
    id: String,
    state: Rc<RefCell<SurveyTurnState>>,
}

impl SurveyTurnParticipant {
    pub fn new(id: String) -> Self {
        Self { id, state: Rc::new(RefCell::new(SurveyTurnState::initial())) }
    }

    pub fn apply(&self, event: &Value) {
        let current = self.state.borrow().clone();
        let next = SurveyParticipantContract::transition(self, current, event);
        SurveyParticipantContract::commit(self, next);
    }
}

impl SurveyParticipantContract for SurveyTurnParticipant {
    fn id(&self) -> &str { &self.id }
    fn events(&self) -> &[&'static str] { SURVEY_TURN_EVENTS }
    fn undoable(&self) -> bool { false }
    fn get_state(&self) -> SurveyTurnState { self.state.borrow().clone() }
    fn commit(&self, next: SurveyTurnState) { *self.state.borrow_mut() = next; }
    fn transition(&self, current: SurveyTurnState, event: &Value) -> SurveyTurnState {
        SurveyTurnState {
            history: observe_history(&current.history, event, current.position),
            position: current.position + 1.0,
        }
    }
}

pub trait SurveyEventDispatcher {
    fn restore_phase(&self) -> String;
    fn attach(&mut self, participant: SurveyTurnParticipant) -> Box<dyn FnOnce()>;
}

struct MountedInner {
    participant: SurveyTurnParticipant,
    attachment: MountedAttachment,
}

enum MountedAttachment {
    Pending,
    Attached { dispose: Box<dyn FnOnce()> },
    Disposed,
}

pub struct MountedSurveyTurnCounter {
    dispatcher: Rc<RefCell<dyn SurveyEventDispatcher>>,
    inner: Rc<RefCell<MountedInner>>,
    when_attached: std::cell::Cell<bool>,
}

impl MountedSurveyTurnCounter {
    /// Simulates the `Promise.resolve().then(() => register(dispatcher.attach(...)))` microtask.
    pub fn resolve_attachment(&self) {
        if self.when_attached.get() {
            return;
        }
        self.when_attached.set(true);
        let participant = self.inner.borrow().participant.clone();
        let registration = self.dispatcher.borrow_mut().attach(participant);
        let mut inner = self.inner.borrow_mut();
        match std::mem::replace(&mut inner.attachment, MountedAttachment::Pending) {
            MountedAttachment::Disposed => {
                inner.attachment = MountedAttachment::Disposed;
                drop(inner);
                registration();
            }
            _ => {
                inner.attachment = MountedAttachment::Attached { dispose: registration };
            }
        }
    }

    pub fn when_attached(&self) -> bool {
        self.when_attached.get()
    }

    fn ready(&self) -> bool {
        self.dispatcher.borrow().restore_phase() == "ready"
    }

    pub fn count(&self) -> Option<f64> {
        if !self.ready() {
            return None;
        }
        let inner = self.inner.borrow();
        if !matches!(inner.attachment, MountedAttachment::Attached { .. }) {
            return None;
        }
        count_of(&inner.participant.get_state().history)
    }

    pub fn recovery(&self) -> Option<SurveyTurnRecovery> {
        if !self.ready() {
            return None;
        }
        let inner = self.inner.borrow();
        if !matches!(inner.attachment, MountedAttachment::Attached { .. }) {
            return None;
        }
        let state = inner.participant.get_state();
        let user_turn_count = count_of(&state.history)?;
        let evaluation = state.history.evaluation.as_ref()?;
        Some(SurveyTurnRecovery {
            user_turn_count,
            first_prompt_at: state.history.first_prompt_at,
            origin: evaluation.origin.clone(),
            trace_id: evaluation.trace_id.clone(),
            ended_at: evaluation.ended_at,
        })
    }

    pub fn dispose(&self) {
        let mut inner = self.inner.borrow_mut();
        if let MountedAttachment::Attached { dispose } = std::mem::replace(&mut inner.attachment, MountedAttachment::Disposed) {
            drop(inner);
            dispose();
            return;
        }
        inner.attachment = MountedAttachment::Disposed;
    }
}

pub fn mount_survey_turn_counter(dispatcher: Rc<RefCell<dyn SurveyEventDispatcher>>) -> MountedSurveyTurnCounter {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let id = format!(
        "session-rating.survey-turns:{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    );
    let participant = SurveyTurnParticipant::new(id);
    MountedSurveyTurnCounter {
        dispatcher,
        inner: Rc::new(RefCell::new(MountedInner {
            participant,
            attachment: MountedAttachment::Pending,
        })),
        when_attached: std::cell::Cell::new(false),
    }
}

pub struct SurveyTurnCounter {
    history: SurveyTurnHistory,
}

impl Default for SurveyTurnCounter {
    fn default() -> Self { Self::new() }
}

impl SurveyTurnCounter {
    pub fn new() -> Self { Self { history: SurveyTurnHistory::default() } }
    pub fn count(&self) -> Option<f64> { count_of(&self.history) }
    pub fn observe(&mut self, record: &Value, position: f64) {
        self.history = observe_history(&self.history, record, position);
    }
    pub fn invalidate(&mut self) {
        self.history.reliable = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_origins() {
        assert_eq!(is_survey_turn_origin(None), None);
        assert_eq!(is_survey_turn_origin(Some(&json!(null))), None);
        assert_eq!(is_survey_turn_origin(Some(&json!({}))), None);
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "user" }))), Some(true));
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "skill_activation", "trigger": "user-slash" }))), Some(true));
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "plugin_command", "trigger": "auto" }))), Some(false));
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "skill_activation" }))), None);
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "shell_command", "phase": "input" }))), Some(true));
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "shell_command", "phase": "output" }))), Some(false));
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "shell_command" }))), None);
        for kind in ["cron_job", "cron_missed", "system_trigger", "task", "background_task", "hook_result", "compaction_summary", "injection", "retry"] {
            assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": kind }))), Some(false));
        }
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": "unknown" }))), None);
        assert_eq!(is_survey_turn_origin(Some(&json!({ "kind": 1 }))), None);
    }

    #[test]
    fn counts_turns_and_requires_prompt_before_user_message() {
        let mut counter = SurveyTurnCounter::new();
        assert_eq!(counter.count(), Some(0.0));
        counter.observe(&json!(null), 0.0);
        assert_eq!(counter.count(), None);
        let mut counter = SurveyTurnCounter::new();
        counter.observe(&json!({ "type": "turn.prompt", "origin": { "kind": "user" }, "time": 10.0 }), 0.0);
        assert_eq!(counter.count(), Some(1.0));
        counter.observe(&json!({ "type": "context.append_message", "message": { "role": "user", "origin": { "kind": "user" } } }), 1.0);
        assert_eq!(counter.count(), Some(1.0));
        counter.observe(&json!({ "type": "turn.ended", "traceId": "tr", "time": 20.0 }), 2.0);
        assert_eq!(counter.count(), Some(1.0));
        // shell_command user message does not mark a user message
        let mut c = SurveyTurnCounter::new();
        c.observe(&json!({ "type": "turn.prompt", "origin": { "kind": "user" } }), 0.0);
        c.observe(&json!({ "type": "context.append_message", "message": { "role": "user", "origin": { "kind": "shell_command", "phase": "input" } } }), 1.0);
        assert_eq!(c.count(), Some(1.0));
        c.observe(&json!({ "type": "turn.ended" }), 2.0);
        assert_eq!(c.count(), Some(1.0));
        c.observe(&json!({ "type": "context.append_message", "message": { "role": "user" } }), 3.0);
        assert_eq!(c.count(), Some(1.0));
        // Inconsistent records keep reliability true but do not count when origin is unknown
        let mut d = SurveyTurnCounter::new();
        d.observe(&json!({ "type": "turn.prompt", "origin": { "kind": "mystery" } }), 0.0);
        assert_eq!(d.count(), None);
        d.invalidate();
        assert_eq!(d.count(), None);
    }

    #[test]
    fn mounted_counter_tracks_restore_phase_and_recovery() {
        struct FakeDispatcher {
            phase: String,
            attached: bool,
            participant: Option<SurveyTurnParticipant>,
            disposed: Rc<RefCell<usize>>,
        }
        impl SurveyEventDispatcher for FakeDispatcher {
            fn restore_phase(&self) -> String { self.phase.clone() }
            fn attach(&mut self, participant: SurveyTurnParticipant) -> Box<dyn FnOnce()> {
                self.attached = true;
                self.participant = Some(participant);
                let disposed = self.disposed.clone();
                Box::new(move || { *disposed.borrow_mut() += 1; })
            }
        }
        let disposed = Rc::new(RefCell::new(0));
        let fake = Rc::new(RefCell::new(FakeDispatcher {
            phase: "restoring".into(),
            attached: false,
            participant: None,
            disposed: disposed.clone(),
        }));
        let dispatcher: Rc<RefCell<dyn SurveyEventDispatcher>> = fake.clone();
        let mounted = mount_survey_turn_counter(dispatcher);
        assert_eq!(mounted.count(), None);
        mounted.resolve_attachment();
        assert!(mounted.when_attached());
        assert_eq!(mounted.count(), None);
        {
            let participant = fake.borrow().participant.clone().unwrap();
            participant.apply(&json!({ "type": "turn.prompt", "origin": { "kind": "user" }, "time": 5.0 }));
            participant.apply(&json!({ "type": "context.append_message", "message": { "role": "user" } }));
            participant.apply(&json!({ "type": "turn.ended", "traceId": "t1", "time": 6.0 }));
        }
        fake.borrow_mut().phase = "ready".into();
        assert_eq!(mounted.count(), Some(1.0));
        let recovery = mounted.recovery().unwrap();
        assert_eq!(recovery.user_turn_count, 1.0);
        assert_eq!(recovery.first_prompt_at, Some(5.0));
        assert_eq!(recovery.origin, json!({ "kind": "user" }));
        assert_eq!(recovery.trace_id.as_deref(), Some("t1"));
        assert_eq!(recovery.ended_at, Some(6.0));
        mounted.dispose();
        assert_eq!(*disposed.borrow(), 1);
        mounted.dispose();
        assert_eq!(*disposed.borrow(), 1);
        assert_eq!(mounted.count(), None);

        // Disposing before the microtask still attaches then immediately disposes the registration.
        let disposed2 = Rc::new(RefCell::new(0));
        let fake2 = Rc::new(RefCell::new(FakeDispatcher {
            phase: "ready".into(), attached: false, participant: None, disposed: disposed2.clone(),
        }));
        let dispatcher2: Rc<RefCell<dyn SurveyEventDispatcher>> = fake2.clone();
        let mounted2 = mount_survey_turn_counter(dispatcher2);
        mounted2.dispose();
        mounted2.resolve_attachment();
        assert!(fake2.borrow().attached);
        assert_eq!(*disposed2.borrow(), 1);
        assert_eq!(mounted2.count(), None);
    }
}
