//! Port of `packages/app-client/src/stores/sessionRating.ts`.
//!
//! The TS store binds Vue refs and Pinia stores. Rust keeps the state machine
//! (observation, evaluation with deadline, open/pending/thanks phases, undo,
//! displacement reporting and display gating) behind injectable environment
//! and API callbacks.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;
use std::rc::Rc;

pub const TS_SOURCE: &str = "packages/app-client/src/stores/sessionRating.ts";
pub const TS_LINES: usize = 279;

pub const TS_FUNCTIONS: &[&str] = &["sessionRatingStore", "enableSessionRating"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("SessionRatingOptions", "interface"),
    ("SESSION_RATING_EVALUATION_DELAY_MS", "const"),
    ("SESSION_RATING_UNDO_WINDOW_MS", "const"),
    ("SESSION_RATING_THANKS_VISIBLE_MS", "const"),
    ("sessionRatingStore", "function"),
    ("enableSessionRating", "function"),
];

pub const SESSION_RATING_EVALUATION_DELAY_MS: i64 = 2000;
pub const SESSION_RATING_EVALUATION_TIMEOUT_MS: i64 = 10_000;
pub const SESSION_RATING_UNDO_WINDOW_MS: i64 = 3000;
pub const SESSION_RATING_THANKS_VISIBLE_MS: i64 = 1600;

#[derive(Clone, Default)]
pub struct SessionRatingOptions {
    pub canPrompt: Option<Rc<dyn Fn(&str) -> bool>>,
}

impl std::fmt::Debug for SessionRatingOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRatingOptions")
            .field("canPrompt", &self.canPrompt.as_ref().map(|cb| Rc::as_ptr(cb) as *const () as usize))
            .finish()
    }
}

#[derive(Clone)]
pub struct Evaluation {
    pub turnId: String,
    pub isUserWatching: Rc<dyn Fn() -> bool>,
    pub deadline: f64,
}

impl std::fmt::Debug for Evaluation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evaluation")
            .field("turnId", &self.turnId)
            .field("isUserWatching", &(Rc::as_ptr(&self.isUserWatching) as *const () as usize))
            .field("deadline", &self.deadline)
            .finish()
    }
}

impl PartialEq for Evaluation {
    fn eq(&self, other: &Self) -> bool {
        self.turnId == other.turnId
            && Rc::ptr_eq(&self.isUserWatching, &other.isUserWatching)
            && self.deadline == other.deadline
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RatingView {
    Closed,
    Open { appearanceId: String, survey: String },
    Pending { appearanceId: String, survey: String, response: String },
    Thanks { appearanceId: String, survey: String, response: String },
}

impl Default for RatingView {
    fn default() -> Self {
        Self::Closed
    }
}

impl RatingView {
    pub fn phase(&self) -> &'static str {
        match self {
            Self::Closed => "closed",
            Self::Open { .. } => "open",
            Self::Pending { .. } => "pending",
            Self::Thanks { .. } => "thanks",
        }
    }

    pub fn appearance_id(&self) -> Option<&str> {
        match self {
            Self::Closed => None,
            Self::Open { appearanceId, .. } | Self::Pending { appearanceId, .. } | Self::Thanks { appearanceId, .. } => {
                Some(appearanceId)
            }
        }
    }

    pub fn survey(&self) -> Option<&str> {
        match self {
            Self::Closed => None,
            Self::Open { survey, .. } | Self::Pending { survey, .. } | Self::Thanks { survey, .. } => Some(survey),
        }
    }
}

#[derive(Clone)]
pub struct Display {
    pub view: RatingView,
    pub turnId: String,
    pub isUserWatching: Rc<dyn Fn() -> bool>,
    pub shown: bool,
}

impl std::fmt::Debug for Display {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Display")
            .field("view", &self.view)
            .field("turnId", &self.turnId)
            .field("isUserWatching", &(Rc::as_ptr(&self.isUserWatching) as *const () as usize))
            .field("shown", &self.shown)
            .finish()
    }
}

impl PartialEq for Display {
    fn eq(&self, other: &Self) -> bool {
        self.view == other.view
            && self.turnId == other.turnId
            && Rc::ptr_eq(&self.isUserWatching, &other.isUserWatching)
            && self.shown == other.shown
    }
}

impl Default for Display {
    fn default() -> Self {
        Self {
            view: RatingView::Closed,
            turnId: String::new(),
            isUserWatching: Rc::new(|| false),
            shown: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RatingReport {
    Shown { appearanceId: String },
    Respond { appearanceId: String, response: String },
    Abandon { appearanceId: String },
}

impl RatingReport {
    pub fn op(&self) -> &'static str {
        match self {
            Self::Shown { .. } => "shown",
            Self::Respond { .. } => "respond",
            Self::Abandon { .. } => "abandon",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RatingOffer {
    pub appearanceId: String,
    pub survey: String,
}

/// Environment the store reads synchronously.
#[derive(Clone)]
pub struct RatingEnv {
    pub now: f64,
    pub connected: bool,
    pub is_user_watching: Rc<dyn Fn(&str) -> bool>,
    pub session_busy: Rc<dyn Fn(&str) -> bool>,
    pub awaiting_user: Rc<dyn Fn(&str) -> bool>,
    pub can_prompt: Rc<dyn Fn(&str) -> bool>,
    pub evaluate: Rc<dyn Fn(&str, &str) -> Option<RatingOffer>>,
    pub report: Rc<dyn Fn(&str, RatingReport)>,
}

impl Default for RatingEnv {
    fn default() -> Self {
        Self {
            now: 0.0,
            connected: true,
            is_user_watching: Rc::new(|_| true),
            session_busy: Rc::new(|_| false),
            awaiting_user: Rc::new(|_| false),
            can_prompt: Rc::new(|_| true),
            evaluate: Rc::new(|_, _| None),
            report: Rc::new(|_, _| {}),
        }
    }
}

pub const CLOSED_VIEW: RatingView = RatingView::Closed;

#[derive(Default)]
pub struct SessionRatingStore {
    enabled: bool,
    displays: HashMap<String, Display>,
    evaluations: HashMap<String, Evaluation>,
    latestTurnBySession: HashMap<String, String>,
    phaseTimers: HashMap<String, u64>,
    nextTimer: u64,
    firedTimers: Vec<u64>,
}

impl SessionRatingStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enable(&mut self) {
        self.enabled = true;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn display(&self, session_id: &str) -> Option<&Display> {
        self.displays.get(session_id)
    }

    pub fn view_of(&self, session_id: &str, env: &RatingEnv) -> RatingView {
        if session_busy(session_id, env) {
            return CLOSED_VIEW;
        }
        self.displays.get(session_id).map(|display| display.view.clone()).unwrap_or(CLOSED_VIEW)
    }

    pub fn observe_turn(&mut self, session_id: &str, turn_id: Option<&str>, running: bool, env: &RatingEnv) {
        if !self.enabled {
            return;
        }
        let latest = self.latestTurnBySession.get(session_id).map(String::as_str);
        if running || latest != turn_id {
            self.displace(session_id, env);
        }
        match turn_id {
            None => {
                self.latestTurnBySession.remove(session_id);
            }
            Some(turn_id) => {
                self.latestTurnBySession.insert(session_id.to_string(), turn_id.to_string());
            }
        }
    }

    /// Arms the 2s evaluation for the latest main turn; the timer callback is
    /// `fire_evaluation` below.
    pub fn note_main_turn_ended(&mut self, session_id: &str, turn_id: &str, is_user_watching: Rc<dyn Fn() -> bool>, env: &RatingEnv) -> Option<u64> {
        if !self.enabled || self.latestTurnBySession.get(session_id).map(String::as_str) != Some(turn_id) {
            return None;
        }
        if self.evaluations.get(session_id).map(|evaluation| evaluation.turnId.as_str()) == Some(turn_id) {
            return None;
        }
        self.cancel_evaluation(session_id);
        let evaluation = Evaluation { turnId: turn_id.to_string(), isUserWatching: is_user_watching, deadline: f64::INFINITY };
        self.evaluations.insert(session_id.to_string(), evaluation);
        self.nextTimer += 1;
        Some(self.nextTimer)
    }

    /// The 2s timer firing: display-gate, set the deadline, then evaluate.
    pub fn fire_evaluation(&mut self, session_id: &str, env: &RatingEnv) {
        let Some(evaluation) = self.evaluations.get(session_id).cloned() else {
            return;
        };
        if !self.can_display(session_id, &evaluation, env) || self.view_of(session_id, env).phase() != "closed" {
            self.cancel_evaluation(session_id);
            return;
        }
        // In TS `current` is the same object as `evaluation`, so the deadline is
        // already updated when `evaluate` checks it; pass the updated value.
        let mut evaluation = evaluation;
        if let Some(current) = self.evaluations.get_mut(session_id) {
            current.deadline = env.now + SESSION_RATING_EVALUATION_TIMEOUT_MS as f64;
            evaluation.deadline = current.deadline;
        }
        self.evaluate(session_id, &evaluation, env);
    }

    pub fn evaluate(&mut self, session_id: &str, evaluation: &Evaluation, env: &RatingEnv) {
        let offer = (env.evaluate)(session_id, &evaluation.turnId);
        if self.evaluations.get(session_id) != Some(evaluation) {
            return;
        }
        if let Some(offer) = offer {
            if env.now >= evaluation.deadline || !self.can_display(session_id, evaluation, env) {
                self.cancel_evaluation(session_id);
                return;
            }
            if self.view_of(session_id, env).phase() != "closed" {
                self.cancel_evaluation(session_id);
                return;
            }
            self.displays.insert(
                session_id.to_string(),
                Display {
                    view: RatingView::Open { appearanceId: offer.appearanceId, survey: offer.survey },
                    turnId: evaluation.turnId.clone(),
                    isUserWatching: evaluation.isUserWatching.clone(),
                    shown: false,
                },
            );
        }
        self.cancel_evaluation(session_id);
    }

    /// The 10s deadline timer firing.
    pub fn expire_evaluation(&mut self, session_id: &str) {
        self.cancel_evaluation(session_id);
    }

    pub fn shown(&mut self, session_id: &str, appearance_id: &str, env: &RatingEnv) {
        let Some(display) = self.displays.get(session_id).cloned() else {
            return;
        };
        if display.shown || display.view.appearance_id() != Some(appearance_id) {
            return;
        }
        if !self.can_display(session_id, &evaluation_of(&display), env) {
            self.drop_display(session_id);
            return;
        }
        if let Some(entry) = self.displays.get_mut(session_id) {
            entry.shown = true;
        }
        (env.report)(session_id, RatingReport::Shown { appearanceId: appearance_id.to_string() });
    }

    pub fn select(&mut self, session_id: &str, appearance_id: &str, response: &str) {
        let Some(display) = self.displays.get(session_id).cloned() else {
            return;
        };
        if display.view.phase() != "open" || display.view.appearance_id() != Some(appearance_id) {
            return;
        }
        let survey = display.view.survey().unwrap_or("").to_string();
        if let Some(entry) = self.displays.get_mut(session_id) {
            entry.shown = true;
            entry.view = RatingView::Pending { appearanceId: appearance_id.to_string(), survey: survey.clone(), response: response.to_string() };
        }
        self.nextTimer += 1;
        self.phaseTimers.insert(session_id.to_string(), self.nextTimer);
    }

    /// The undo-window timer firing: move to thanks and report the response.
    pub fn fire_undo_window(&mut self, session_id: &str, env: &RatingEnv) {
        let Some(display) = self.displays.get(session_id).cloned() else {
            return;
        };
        let RatingView::Pending { appearanceId, survey, response } = display.view else {
            return;
        };
        if let Some(entry) = self.displays.get_mut(session_id) {
            entry.view = RatingView::Thanks { appearanceId: appearanceId.clone(), survey, response: response.clone() };
        }
        (env.report)(session_id, RatingReport::Respond { appearanceId, response });
        self.nextTimer += 1;
        self.phaseTimers.insert(session_id.to_string(), self.nextTimer);
    }

    /// The thanks-visible timer firing.
    pub fn fire_thanks_visible(&mut self, session_id: &str) {
        self.drop_display(session_id);
    }

    pub fn undo(&mut self, session_id: &str, appearance_id: &str) {
        let Some(display) = self.displays.get(session_id).cloned() else {
            return;
        };
        if display.view.phase() != "pending" || display.view.appearance_id() != Some(appearance_id) {
            return;
        }
        self.clear_phase_timer(session_id);
        if let Some(entry) = self.displays.get_mut(session_id) {
            entry.view = RatingView::Open {
                appearanceId: appearance_id.to_string(),
                survey: display.view.survey().unwrap_or("").to_string(),
            };
        }
    }

    pub fn displace(&mut self, session_id: &str, env: &RatingEnv) {
        self.cancel_evaluation(session_id);
        let display = self.displays.get(session_id).cloned();
        let view = display.as_ref().map(|display| display.view.clone()).unwrap_or_default();
        self.drop_display(session_id);
        match view {
            RatingView::Pending { appearanceId, response, .. } => {
                (env.report)(session_id, RatingReport::Respond { appearanceId, response });
            }
            RatingView::Open { appearanceId, .. } if display.map(|display| display.shown) == Some(true) => {
                (env.report)(session_id, RatingReport::Abandon { appearanceId });
            }
            _ => {}
        }
    }

    pub fn end_session(&mut self, session_id: &str, env: &RatingEnv) {
        self.displace(session_id, env);
        self.latestTurnBySession.remove(session_id);
    }

    pub fn can_display(&self, session_id: &str, context: &Evaluation, env: &RatingEnv) -> bool {
        self.enabled
            && env.connected
            && self.latestTurnBySession.get(session_id).map(String::as_str) == Some(context.turnId.as_str())
            && (context.isUserWatching)()
            && !(env.session_busy)(session_id)
            && !(env.awaiting_user)(session_id)
            && (env.can_prompt)(session_id)
    }

    pub fn reset(&mut self) {
        self.cancel_all_evaluations();
        self.phaseTimers.clear();
        self.displays.clear();
        self.latestTurnBySession.clear();
        self.enabled = false;
    }

    pub fn on_connection_lost(&mut self) {
        self.cancel_all_evaluations();
    }

    /// Session switch: cancel the previous evaluation and drop an unshown bubble.
    pub fn on_active_session_changed(&mut self, previous: &str) {
        self.cancel_evaluation(previous);
        if self.displays.get(previous).map(|display| display.shown) == Some(false) {
            self.drop_display(previous);
        }
    }

    pub fn cancel_all_evaluations(&mut self) {
        let ids: Vec<String> = self.evaluations.keys().cloned().collect();
        for id in ids {
            self.cancel_evaluation(&id);
        }
        let unshown: Vec<String> = self
            .displays
            .iter()
            .filter(|(_, display)| !display.shown)
            .map(|(id, _)| id.clone())
            .collect();
        for id in unshown {
            self.drop_display(&id);
        }
    }

    pub fn cancel_evaluation(&mut self, session_id: &str) {
        self.evaluations.remove(session_id);
    }

    pub fn drop_display(&mut self, session_id: &str) {
        self.clear_phase_timer(session_id);
        self.displays.remove(session_id);
    }

    pub fn clear_phase_timer(&mut self, session_id: &str) {
        if let Some(timer) = self.phaseTimers.remove(session_id) {
            self.firedTimers.push(timer);
        }
    }

    pub fn pending_evaluations(&self) -> usize {
        self.evaluations.len()
    }
}

fn evaluation_of(display: &Display) -> Evaluation {
    Evaluation {
        turnId: display.turnId.clone(),
        isUserWatching: display.isUserWatching.clone(),
        deadline: f64::INFINITY,
    }
}

pub fn session_busy(session_id: &str, env: &RatingEnv) -> bool {
    (env.session_busy)(session_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct World {
        now: Cell<f64>,
        connected: Cell<bool>,
        watching: Cell<bool>,
        busy: Cell<bool>,
        awaiting: Cell<bool>,
        can_prompt: Cell<bool>,
        offer: RefCell<Option<RatingOffer>>,
        reports: std::rc::Rc<RefCell<Vec<(String, RatingReport)>>>,
    }

    impl World {
        fn new() -> Self {
            let world = Self::default();
            world.connected.set(true);
            world.watching.set(true);
            world.can_prompt.set(true);
            world
        }

        fn env(&self) -> RatingEnv {
            let offer = self.offer.clone();
            let reports = self.reports.clone();
            let watching = self.watching.clone();
            let busy = self.busy.clone();
            let awaiting = self.awaiting.clone();
            let can_prompt = self.can_prompt.clone();
            RatingEnv {
                now: self.now.get(),
                connected: self.connected.get(),
                is_user_watching: Rc::new(move |_| watching.get()),
                session_busy: Rc::new(move |_| busy.get()),
                awaiting_user: Rc::new(move |_| awaiting.get()),
                can_prompt: Rc::new(move |_| can_prompt.get()),
                evaluate: Rc::new(move |_, _| offer.borrow().clone()),
                report: Rc::new(move |session, action| reports.borrow_mut().push((session.to_string(), action))),
            }
        }
    }

    fn open_display(appearance: &str) -> Display {
        Display {
            view: RatingView::Open { appearanceId: appearance.to_string(), survey: "sv".into() },
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn evaluates_and_opens_when_allowed() {
        let world = World::new();
        *world.offer.borrow_mut() = Some(RatingOffer { appearanceId: "ap1".into(), survey: "survey".into() });
        let env = world.env();
        let mut store = SessionRatingStore::new();
        store.enable();
        store.observe_turn("s1", Some("t1"), false, &env);
        assert!(store.note_main_turn_ended("s1", "t1", Rc::new(|| true), &env).is_some());
        assert_eq!(store.pending_evaluations(), 1);
        store.fire_evaluation("s1", &env);
        let view = store.view_of("s1", &env);
        assert_eq!(view.phase(), "open");
        assert_eq!(view.appearance_id(), Some("ap1"));
        assert_eq!(store.pending_evaluations(), 0);
    }

    #[core::prelude::v1::test]
    fn blocks_display_when_busy_or_not_watching() {
        let world = World::new();
        *world.offer.borrow_mut() = Some(RatingOffer { appearanceId: "ap1".into(), survey: "survey".into() });
        let mut store = SessionRatingStore::new();
        store.enable();
        store.observe_turn("s1", Some("t1"), false, &world.env());
        world.watching.set(false);
        assert!(store.note_main_turn_ended("s1", "t1", Rc::new(|| false), &world.env()).is_some());
        store.fire_evaluation("s1", &world.env());
        assert_eq!(store.view_of("s1", &world.env()).phase(), "closed");

        world.watching.set(true);
        world.busy.set(true);
        assert!(store.note_main_turn_ended("s1", "t1", Rc::new(|| true), &world.env()).is_some());
        store.fire_evaluation("s1", &world.env());
        assert_eq!(store.view_of("s1", &world.env()).phase(), "closed");
        assert_eq!(store.display("s1"), None);
    }

    #[core::prelude::v1::test]
    fn select_undo_and_thanks_lifecycle() {
        let world = World::new();
        let env = world.env();
        let mut store = SessionRatingStore::new();
        store.enable();
        store.displays.insert("s1".to_string(), open_display("ap1"));
        store.select("s1", "other", "good");
        assert_eq!(store.display("s1").unwrap().view.phase(), "open");
        store.select("s1", "ap1", "good");
        assert_eq!(store.display("s1").unwrap().view.phase(), "pending");
        assert!(store.phaseTimers.contains_key("s1"));
        store.undo("s1", "ap1");
        assert_eq!(store.display("s1").unwrap().view.phase(), "open");
        assert!(!store.phaseTimers.contains_key("s1"));
        store.select("s1", "ap1", "good");
        store.fire_undo_window("s1", &env);
        assert_eq!(store.display("s1").unwrap().view.phase(), "thanks");
        assert_eq!(world.reports.borrow()[0].1.op(), "respond");
        store.fire_thanks_visible("s1");
        assert!(store.display("s1").is_none());
    }

    #[core::prelude::v1::test]
    fn displacement_reports_pending_and_shown_open() {
        let world = World::new();
        let env = world.env();
        let mut store = SessionRatingStore::new();
        store.displays.insert(
            "s1".to_string(),
            Display {
                view: RatingView::Pending { appearanceId: "a".into(), survey: "s".into(), response: "r".into() },
                ..Default::default()
            },
        );
        store.displays.insert(
            "s2".to_string(),
            Display { shown: true, ..open_display("b") },
        );
        store.displays.insert("s3".to_string(), open_display("c"));
        store.displace("s1", &env);
        store.displace("s2", &env);
        store.displace("s3", &env);
        let ops: Vec<&str> = world.reports.borrow().iter().map(|(_, report)| report.op()).collect();
        assert_eq!(ops, vec!["respond", "abandon"]);
        assert!(store.display("s3").is_none());
    }

    #[core::prelude::v1::test]
    fn session_switches_and_connection_loss_clean_up() {
        let mut store = SessionRatingStore::new();
        store.enable();
        store.displays.insert("s1".to_string(), open_display("a"));
        store.on_active_session_changed("s1");
        assert!(store.display("s1").is_none());
        store.displays.insert("s2".to_string(), Display { shown: true, ..open_display("a") });
        store.on_active_session_changed("s2");
        assert!(store.display("s2").is_some());
        store.on_connection_lost();
        assert!(store.display("s2").is_some(), "shown bubbles survive");
        store.reset();
        assert!(!store.is_enabled());
        assert!(store.display("s2").is_none());
    }
}

pub fn awaiting_user(approvals_count: usize, questions_count: usize) -> bool {
    approvals_count > 0 || questions_count > 0
}

pub fn drop(displays: &mut std::collections::HashMap<String, Display>, session_id: &str) -> bool {
    displays.remove(session_id).is_some()
}

pub fn on_visibility_change(visible: bool, store: &mut SessionRatingStore) -> bool {
    if visible {
        return false;
    }
    store.cancel_all_evaluations();
    true
}

pub fn report(session_id: &str, op: &str, appearance_id: &str, response: Option<&str>) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "sessionId": session_id,
        "op": op,
        "appearanceId": appearance_id,
    });
    if let Some(r) = response {
        payload["response"] = serde_json::Value::String(r.to_string());
    }
    payload
}

pub fn schedule_phase(
    timers: &mut std::collections::HashMap<String, u64>,
    session_id: &str,
    delay_ms: u64,
    now_ms: u64,
) {
    timers.insert(session_id.to_string(), now_ms.saturating_add(delay_ms));
}

pub fn session_rating_store() -> SessionRatingStore {
    SessionRatingStore::new()
}

pub fn enable_session_rating() -> SessionRatingStore {
    let mut store = SessionRatingStore::new();
    store.enable();
    store
}
