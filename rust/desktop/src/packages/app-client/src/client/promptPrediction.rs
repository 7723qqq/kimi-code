//! Port of `packages/app-client/src/client/promptPrediction.ts`.
//!
//! The TS module wraps Vue refs around a next-prompt prediction request. Rust
//! keeps the state machine: one attempt per session/source, pending and latest
//! turn slots, parking while input is non-empty, and accept routing.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeSet;
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-client/src/client/promptPrediction.ts";
pub const TS_LINES: usize = 259;

pub const TS_FUNCTIONS: &[&str] = &["createPromptPrediction"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("createPromptPrediction", "function")];

pub const PROMPT_PREDICTION_MAX_TURN_AGE_MS: f64 = 15.0 * 60.0 * 1000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct EndedPredictionTurn {
    pub sessionId: String,
    pub sourceId: String,
    pub turnId: u64,
    pub endedAt: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcceptKey {
    Tab,
    Right,
}

impl AcceptKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Tab => "tab",
            Self::Right => "right",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnTarget {
    pub sessionId: String,
    pub sourceId: String,
    pub turnId: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivePrediction {
    pub sessionId: String,
    pub sourceId: String,
    pub turnId: u64,
    pub predictionId: String,
    pub startedAt: f64,
    pub parked: bool,
    pub acceptKey: Option<AcceptKey>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredictionSuggestion {
    pub active: ActivePrediction,
    pub text: String,
    pub accepted: bool,
    pub acceptedRevision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredictionRequest {
    pub sessionId: String,
    pub predictionId: String,
    pub expectedTurnId: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PredictionRequestOutcome {
    pub request: PredictionRequest,
    pub prediction: Option<String>,
}

pub trait PredictionHost {
    fn is_active_session(&self, session_id: &str) -> bool;
    fn can_predict(&self, session_id: &str) -> bool;
    fn has_empty_input(&self, session_id: &str) -> bool;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopPredictionHost {
    pub active_session_id: Option<String>,
    pub can_predict_flag: bool,
    pub input_empty: bool,
}

impl PredictionHost for DesktopPredictionHost {
    fn is_active_session(&self, session_id: &str) -> bool {
        self.active_session_id.as_deref() == Some(session_id)
    }
    fn can_predict(&self, _session_id: &str) -> bool { self.can_predict_flag }
    fn has_empty_input(&self, _session_id: &str) -> bool { self.input_empty }
}

pub trait PredictionApi {
    fn predict_next_prompt(&mut self, request: &PredictionRequest) -> Option<String>;
}

#[derive(Default)]
pub struct DesktopPredictionApi;

impl PredictionApi for DesktopPredictionApi {
    fn predict_next_prompt(&mut self, _request: &PredictionRequest) -> Option<String> { None }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackedPrediction {
    Shown,
    Accepted,
    Submitted { edited: bool },
}

pub struct PromptPrediction<'a> {
    host: &'a dyn PredictionHost,
    api: Rc<std::cell::RefCell<dyn PredictionApi>>,
    now: Rc<dyn Fn() -> f64>,
    new_id: Rc<dyn Fn() -> String>,
    pub suggestion: Option<PredictionSuggestion>,
    pub active: Option<ActivePrediction>,
    pub pending: Option<TurnTarget>,
    pub latestTurn: Option<TurnTarget>,
    attempted: BTreeSet<String>,
    pub lastEndedBySession: std::collections::BTreeMap<String, EndedPredictionTurn>,
    pub tracked: Vec<TrackedPrediction>,
}

pub fn is_predictable_turn(turn: Option<&EndedPredictionTurn>) -> bool {
    turn.is_some()
}

pub fn create_prompt_prediction<'a>(
    host: &'a dyn PredictionHost,
    api: Rc<std::cell::RefCell<dyn PredictionApi>>,
    now: Rc<dyn Fn() -> f64>,
    new_id: Rc<dyn Fn() -> String>,
) -> PromptPrediction<'a> {
    PromptPrediction::new(host, api, now, new_id)
}

impl<'a> PromptPrediction<'a> {
    pub fn new(
        host: &'a dyn PredictionHost,
        api: Rc<std::cell::RefCell<dyn PredictionApi>>,
        now: Rc<dyn Fn() -> f64>,
        new_id: Rc<dyn Fn() -> String>,
    ) -> Self {
        Self {
            host,
            api,
            now,
            new_id,
            suggestion: None,
            active: None,
            pending: None,
            latestTurn: None,
            attempted: BTreeSet::new(),
            lastEndedBySession: std::collections::BTreeMap::new(),
            tracked: Vec::new(),
        }
    }

    pub fn is_fresh_ended_turn(&self, turn: &EndedPredictionTurn) -> bool {
        (self.now)() - turn.endedAt <= PROMPT_PREDICTION_MAX_TURN_AGE_MS
    }

    pub fn record_turn_ended(&mut self, turn: EndedPredictionTurn) {
        self.reduce_turn_ended(&turn.sessionId, &turn.sourceId, turn.turnId, Some(turn.endedAt));
    }

    pub fn reduce_turn_ended(&mut self, session_id: &str, source_id: &str, turn_id: u64, ended_at: Option<f64>) {
        let next = EndedPredictionTurn {
            sessionId: session_id.to_string(),
            sourceId: source_id.to_string(),
            turnId: turn_id,
            endedAt: ended_at.unwrap_or_else(|| (self.now)()),
        };
        if let Some(existing) = self.lastEndedBySession.get(session_id) {
            if existing.sourceId == next.sourceId && existing.turnId == next.turnId {
                return;
            }
        }
        self.lastEndedBySession.insert(session_id.to_string(), next);
    }

    pub fn handle_turns_removed(&mut self, session_id: &str, turn_ids: &[String]) {
        if let Some(current) = self.lastEndedBySession.get(session_id) {
            if turn_ids.iter().any(|id| id == &current.sourceId) {
                self.lastEndedBySession.remove(session_id);
            }
        }
        if self.latestTurn.as_ref().is_some_and(|t| t.sessionId == session_id && turn_ids.iter().any(|id| id == &t.sourceId)) {
            self.latestTurn = None;
        }
        if self.pending.as_ref().is_some_and(|t| t.sessionId == session_id && turn_ids.iter().any(|id| id == &t.sourceId)) {
            self.pending = None;
        }
        if self.active.as_ref().is_some_and(|t| t.sessionId == session_id && turn_ids.iter().any(|id| id == &t.sourceId)) {
            self.active = None;
        }
        if self.suggestion.as_ref().is_some_and(|s| s.active.sessionId == session_id && turn_ids.iter().any(|id| id == &s.active.sourceId)) {
            self.suggestion = None;
        }
    }

    pub fn clear_pending(&mut self, session_id: Option<&str>) {
        let Some(pending) = &self.pending else {
            return;
        };
        if session_id.is_some_and(|session| pending.sessionId != session) {
            return;
        }
        self.pending = None;
    }

    pub fn clear_for_session(&mut self, session_id: Option<&str>) {
        self.clear_pending(session_id);
        if self.active.as_ref().is_some_and(|active| session_id.is_none_or(|session| active.sessionId == session)) {
            self.active = None;
        }
        if self.suggestion.as_ref().is_some_and(|current| session_id.is_none_or(|session| current.active.sessionId == session)) {
            self.suggestion = None;
        }
    }

    pub fn handle_turn_started(&mut self, session_id: &str) {
        if !self.host.is_active_session(session_id) {
            return;
        }
        self.latestTurn = None;
        self.clear_for_session(Some(session_id));
    }

    fn attempted_key(target: &TurnTarget) -> String {
        format!("{}:{}", target.sessionId, target.sourceId)
    }

    /// Starts the request for the pending turn when allowed. Returns the
    /// request the caller should run (its outcome is fed to `settle`).
    pub fn refresh(&mut self) -> Option<PredictionRequest> {
        let next = self.pending.clone()?;
        if self.active.is_some() || !self.host.can_predict(&next.sessionId) || !self.host.has_empty_input(&next.sessionId) {
            return None;
        }
        let key = Self::attempted_key(&next);
        self.pending = None;
        if self.attempted.contains(&key) {
            return None;
        }
        self.attempted.insert(key);
        let active = ActivePrediction {
            sessionId: next.sessionId.clone(),
            sourceId: next.sourceId.clone(),
            turnId: next.turnId,
            predictionId: (self.new_id)(),
            startedAt: (self.now)(),
            parked: false,
            acceptKey: None,
        };
        self.active = Some(active.clone());
        let request = PredictionRequest { sessionId: active.sessionId, predictionId: active.predictionId, expectedTurnId: active.turnId };
        // TS fires `api.predictNextPrompt(...)` here; the promise settles later.
        let _ = self.api.borrow_mut().predict_next_prompt(&request);
        Some(request)
    }

    /// The prediction promise resolved: publish the suggestion (tracking it),
    /// clear the active slot and immediately try the next pending turn.
    pub fn settle(&mut self, outcome: &PredictionRequestOutcome) {
        let Some(current) = self.active.clone() else {
            return;
        };
        if current.predictionId != outcome.request.predictionId {
            return;
        }
        if let Some(prediction) = &outcome.prediction {
            if self.host.can_predict(&current.sessionId) {
                let parked = current.parked || !self.host.has_empty_input(&current.sessionId);
                self.suggestion = Some(PredictionSuggestion {
                    active: ActivePrediction { parked, ..current.clone() },
                    text: prediction.clone(),
                    accepted: false,
                    acceptedRevision: 0,
                });
                self.tracked.push(TrackedPrediction::Shown);
                if let Some(key) = current.acceptKey {
                    self.accept(key);
                }
            }
        }
        self.active = None;
        let _ = self.refresh();
    }

    pub fn handle_turn_ended(&mut self, session_id: &str, source_id: &str, turn_id: u64, completed: bool) {
        if !self.host.is_active_session(session_id) {
            return;
        }
        self.latestTurn = None;
        self.clear_for_session(Some(session_id));
        if !completed {
            return;
        }
        let target = TurnTarget { sessionId: session_id.to_string(), sourceId: source_id.to_string(), turnId: turn_id };
        self.latestTurn = Some(target.clone());
        self.pending = Some(target);
        let _ = self.refresh();
    }

    /// Typing: pending work is dropped and the active/suggested prediction parks.
    pub fn handle_input(&mut self) {
        self.clear_pending(None);
        if let Some(active) = &mut self.active {
            let empty = self.host.has_empty_input(&active.sessionId);
            active.parked = active.parked || !empty;
            if !empty {
                active.acceptKey = None;
            }
        }
        if let Some(suggestion) = &self.suggestion {
            if !suggestion.accepted {
                let parked = suggestion.active.parked || !self.host.has_empty_input(&suggestion.active.sessionId);
                let mut next = suggestion.clone();
                next.active.parked = parked;
                self.suggestion = Some(next);
            }
        }
    }

    /// Submit clears the suggestion and reports whether the accepted text was edited.
    pub fn handle_submit(&mut self, text: &str) {
        self.clear_pending(None);
        let Some(current) = self.suggestion.take() else {
            return;
        };
        if !current.accepted {
            return;
        }
        self.tracked.push(TrackedPrediction::Submitted { edited: text != current.text });
    }

    pub fn can_attempt_prediction(&self) -> bool {
        let Some(target) = &self.latestTurn else {
            return false;
        };
        self.host.is_active_session(&target.sessionId) && !self.attempted.contains(&Self::attempted_key(target))
    }

    /// Accept: returns the inserted text when a suggestion exists, records the
    /// key on an in-flight request, or starts a prediction for the latest turn.
    pub fn accept(&mut self, key: AcceptKey) -> Option<String> {
        if let Some(current) = self.suggestion.clone() {
            if !self.host.can_predict(&current.active.sessionId) || !self.host.has_empty_input(&current.active.sessionId) {
                return None;
            }
            self.suggestion = Some(PredictionSuggestion { accepted: true, acceptedRevision: current.acceptedRevision + 1, ..current.clone() });
            self.tracked.push(TrackedPrediction::Accepted);
            return Some(current.text);
        }
        if let Some(active) = &mut self.active {
            if !self.host.can_predict(&active.sessionId) || !self.host.has_empty_input(&active.sessionId) {
                return None;
            }
            active.acceptKey = Some(key);
            return None;
        }
        let target = self.latestTurn.clone()?;
        if !self.host.is_active_session(&target.sessionId) {
            return None;
        }
        self.pending = Some(target);
        let _ = self.refresh();
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Default)]
    struct Host {
        active_session: Option<String>,
        can_predict: bool,
        empty_input: Cell<bool>,
    }

    impl PredictionHost for Host {
        fn is_active_session(&self, session_id: &str) -> bool {
            self.active_session.as_deref() == Some(session_id)
        }
        fn can_predict(&self, _: &str) -> bool {
            self.can_predict
        }
        fn has_empty_input(&self, _: &str) -> bool {
            self.empty_input.get()
        }
    }

    struct Api {
        prediction: Option<String>,
        requests: Vec<PredictionRequest>,
    }

    impl PredictionApi for Api {
        fn predict_next_prompt(&mut self, request: &PredictionRequest) -> Option<String> {
            self.requests.push(request.clone());
            self.prediction.clone()
        }
    }

    fn harness<'h>(host: &'h Host, prediction: Option<&str>) -> (PromptPrediction<'h>, Rc<std::cell::RefCell<Api>>) {
        let api = Rc::new(std::cell::RefCell::new(Api { prediction: prediction.map(str::to_string), requests: vec![] }));
        let counter = Rc::new(Cell::new(0));
        let new_id = Rc::new(move || {
            counter.set(counter.get() + 1);
            format!("id-{}", counter.get())
        });
        let prediction = PromptPrediction::new(host, api.clone(), Rc::new(|| 100.0), new_id);
        (prediction, api)
    }

    fn host() -> Host {
        Host { active_session: Some("s1".into()), can_predict: true, empty_input: Cell::new(true) }
    }

    #[core::prelude::v1::test]
    fn predicts_once_per_turn_and_publishes() {
        let host = host();
        let (mut prediction, api) = harness(&host, Some("hello"));
        prediction.handle_turn_ended("s1", "src", 3, true);
        assert_eq!(prediction.latestTurn.as_ref().unwrap().turnId, 3);
        let request = prediction.refresh();
        assert!(request.is_none(), "handle_turn_ended already started it");
        assert_eq!(api.borrow().requests.len(), 1);
        let outcome = PredictionRequestOutcome { request: api.borrow().requests[0].clone(), prediction: Some("hello".into()) };
        prediction.settle(&outcome);
        let suggestion = prediction.suggestion.clone().unwrap();
        assert_eq!(suggestion.text, "hello");
        assert!(!suggestion.accepted);
        assert_eq!(prediction.tracked, vec![TrackedPrediction::Shown]);
        // A second turn in the same session with the same source is not attempted again.
        prediction.handle_turn_ended("s1", "src", 4, true);
        assert!(!prediction.can_attempt_prediction());
    }

    #[core::prelude::v1::test]
    fn incomplete_turn_clears_without_predicting() {
        let host = host();
        let (mut prediction, api) = harness(&host, Some("x"));
        prediction.handle_turn_ended("s1", "src", 1, false);
        assert!(prediction.latestTurn.is_none());
        assert!(api.borrow().requests.is_empty());
        // Non-active sessions are ignored.
        prediction.handle_turn_ended("other", "src", 1, true);
        assert!(prediction.latestTurn.is_none());
        assert!(prediction.handle_turn_started_clears());
    }

    impl PromptPrediction<'_> {
        fn handle_turn_started_clears(&mut self) -> bool {
            self.handle_turn_started("s1");
            self.latestTurn.is_none() && self.suggestion.is_none() && self.active.is_none()
        }
    }

    #[core::prelude::v1::test]
    fn parking_and_accept_routing() {
        let host = host();
        let (mut prediction, api) = harness(&host, Some("next"));
        prediction.handle_turn_ended("s1", "src", 1, true);
        host.empty_input.set(false);
        prediction.handle_input();
        assert!(prediction.active.as_ref().unwrap().parked);
        host.empty_input.set(true);
        prediction.handle_input();
        let outcome = PredictionRequestOutcome { request: api.borrow().requests[0].clone(), prediction: Some("next".into()) };
        prediction.settle(&outcome);
        // Accepting returns the text and bumps the revision.
        assert_eq!(prediction.accept(AcceptKey::Tab), Some("next".to_string()));
        let suggestion = prediction.suggestion.clone().unwrap();
        assert!(suggestion.accepted);
        assert_eq!(suggestion.acceptedRevision, 1);
        assert!(prediction.tracked.contains(&TrackedPrediction::Accepted));
        // Submitting an accepted suggestion reports whether it was edited.
        prediction.handle_submit("next!");
        assert!(prediction.tracked.contains(&TrackedPrediction::Submitted { edited: true }));
    }

    #[core::prelude::v1::test]
    fn accept_records_key_on_inflight_request() {
        let host = host();
        let (mut prediction, api) = harness(&host, None);
        prediction.handle_turn_ended("s1", "src", 1, true);
        let accepted = prediction.accept(AcceptKey::Right);
        assert_eq!(accepted, None);
        assert_eq!(prediction.active.as_ref().unwrap().acceptKey, Some(AcceptKey::Right));
        let outcome = PredictionRequestOutcome { request: api.borrow().requests[0].clone(), prediction: Some("late".into()) };
        prediction.settle(&outcome);
        // The key was consumed once the suggestion appeared.
        let suggestion = prediction.suggestion.clone().unwrap();
        assert!(suggestion.accepted);
        assert_eq!(AcceptKey::Tab.as_str(), "tab");
        assert_eq!(AcceptKey::Right.as_str(), "right");
    }

    #[core::prelude::v1::test]
    fn accept_without_suggestion_starts_latest_turn() {
        let host = host();
        let (mut prediction, api) = harness(&host, Some("z"));
        prediction.handle_turn_ended("s1", "src", 5, true);
        // The first request settles (nothing is published for it).
        let first = api.borrow().requests[0].clone();
        prediction.settle(&PredictionRequestOutcome { request: first, prediction: None });
        // Reset the attempted slot by simulating a fresh controller.
        prediction.attempted.clear();
        prediction.latestTurn = Some(TurnTarget { sessionId: "s1".into(), sourceId: "src".into(), turnId: 5 });
        assert_eq!(prediction.accept(AcceptKey::Tab), None);
        assert_eq!(api.borrow().requests.len(), 2);
        // Not active anymore: accept does nothing.
        prediction.suggestion = None;
        prediction.active = None;
        let host2 = Host::default();
        let (mut idle, _) = harness(&host2, None);
        idle.latestTurn = Some(TurnTarget { sessionId: "s9".into(), sourceId: "x".into(), turnId: 1 });
        assert_eq!(idle.accept(AcceptKey::Tab), None);
    }
}
