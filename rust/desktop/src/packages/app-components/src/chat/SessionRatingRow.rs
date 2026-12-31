//! Port of `packages/app-components/src/chat/SessionRatingRow.vue` (623 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-components/src/chat/SessionRatingRow.vue";
pub const TS_LINES: usize = 623;

pub const TS_FUNCTIONS: &[&str] = &[
    "reducedMotion",
    "afterPaint",
    "track",
    "clearAnswer",
    "beginAnswer",
    "fly",
    "land",
    "resetToQuestion",
    "moveFocusToUndo",
    "choose",
    "undo",
    "faceButtons",
    "moveFocus",
    "onKeydown",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("RatingStage", "type"),
];

pub const ENTRANCE_GUARD_MS: f64 = 600.0;
pub const PICK_MS: f64 = 150.0;
pub const FLY_MS: f64 = 480.0;
pub const GHOST_FADE_MS: f64 = 320.0;
pub const LAND_CLASS_MS: f64 = 520.0;
pub const BURST_MS: f64 = 900.0;
pub const BLINK_AT_MS: f64 = 720.0;
pub const BLINK_CLASS_MS: f64 = 300.0;
pub const RESPONSES: &[&str] = &["bad", "fine", "good"];

pub type RatingStage = String;
pub const RATING_STAGE_VALUES: &[&str] = &["question", "picking", "result"];

pub fn eyes(response: &str) -> (&'static str, &'static str) {
    match response {
        "bad" => ("M7.5 9.9L10.5 11.7 7.5 13.5", "M16.5 9.9L13.5 11.7 16.5 13.5"),
        "fine" => ("M9 9.9V13.5", "M15 9.9V13.5"),
        _ => ("M7.3 13.3C7.3 9.1 10.7 9.1 10.7 13.3", "M13.3 13.3C13.3 9.1 16.7 9.1 16.7 13.3"),
    }
}

pub fn label_key(response: &str) -> &'static str {
    match response {
        "bad" => "conversation.sessionRatingBad",
        "fine" => "conversation.sessionRatingFine",
        _ => "conversation.sessionRatingGood",
    }
}

pub fn session_rating_row_el(selected: Option<&str>, locale: Locale, th: Theme) -> Div {
    let mut row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.));
    for resp in RESPONSES {
        let active = selected == Some(*resp);
        row = row.child(
            div()
                .rounded(px(6.))
                .bg(if active { th.accent_soft } else { th.hover })
                .px(px(8.))
                .py(px(3.))
                .text_color(if active { th.accent } else { th.muted })
                .child(t(locale, label_key(resp)).to_string()),
        );
    }
    row
}

pub fn label_for(response: &str, locale: Locale) -> &'static str {
    t(locale, label_key(response))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spark {
    pub angle: String,
    pub distance: String,
    pub dot: bool,
}

pub fn sparks() -> Vec<Spark> {
    (0..10)
        .map(|index| Spark {
            angle: format!("{}deg", index * 36 + 18),
            distance: format!("{}px", if index % 2 == 1 { -15 } else { -19 }),
            dot: index % 2 == 1,
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub view: Value,
    pub standalone: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GhostText {
    pub text: String,
    pub left: f64,
    pub top: f64,
}

pub fn view_phase(view: &Value) -> &str {
    view.get("phase").and_then(Value::as_str).unwrap_or("closed")
}

pub fn view_response(view: &Value) -> Option<String> {
    view.get("response").and_then(Value::as_str).map(str::to_string)
}

pub fn view_appearance_id(view: &Value) -> String {
    view.get("appearanceId").and_then(Value::as_str).unwrap_or("").to_string()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionRatingRowState {
    pub armed: bool,
    pub stage: String,
    pub picked: Option<String>,
    pub flying: bool,
    pub landing: bool,
    pub blinking: bool,
    pub bursting: bool,
    pub entering: bool,
    pub lane_intro: bool,
    pub ghost: Option<GhostText>,
    pub shown_emitted: bool,
    pub shown_observer_attached: bool,
    pub focus_undo_after_flight: bool,
    pub focus_undo_pending: bool,
    pub pending_timers: Vec<f64>,
}

impl SessionRatingRowState {
    pub fn new(view: &Value) -> Self {
        let phase = view_phase(view);
        let mut state = Self {
            armed: false,
            stage: if phase == "open" { "question" } else { "result" }.to_string(),
            picked: None,
            flying: false,
            landing: false,
            blinking: false,
            bursting: false,
            entering: true,
            lane_intro: false,
            ghost: None,
            shown_emitted: false,
            shown_observer_attached: false,
            focus_undo_after_flight: false,
            focus_undo_pending: false,
            pending_timers: Vec::new(),
        };
        if phase != "open" {
            state.picked = view_response(view);
        }
        state
    }

    pub fn chosen(&self, view: &Value) -> Option<String> {
        if view_phase(view) == "open" {
            None
        } else {
            view_response(view)
        }
    }

    pub fn schedule_mount(&mut self, view: &Value, has_intersection_observer: bool, root_present: bool) -> Option<String> {
        if has_intersection_observer && root_present {
            self.shown_observer_attached = true;
        } else if !self.shown_emitted {
            self.shown_emitted = true;
            let appearance = view_appearance_id(view);
            if !appearance.is_empty() {
                return Some(appearance);
            }
        }
        self.pending_timers.push(ENTRANCE_GUARD_MS);
        None
    }

    pub fn on_intersect(&mut self, view: &Value, intersecting: bool) -> Option<String> {
        if !intersecting || !self.shown_observer_attached || self.shown_emitted {
            return None;
        }
        self.shown_observer_attached = false;
        self.shown_emitted = true;
        let appearance = view_appearance_id(view);
        if appearance.is_empty() { None } else { Some(appearance) }
    }

    pub fn on_entrance_guard(&mut self) {
        self.armed = true;
    }

    fn reduced_motion(flag: bool) -> bool {
        flag
    }

    fn after_paint(&mut self) {
        self.on_after_paint();
    }

    pub fn on_after_paint(&mut self) {
        self.entering = false;
    }

    pub fn unmount(&mut self) {
        self.shown_observer_attached = false;
        self.shown_emitted = false;
        self.clear_answer();
    }

    pub fn clear_answer(&mut self) {
        self.pending_timers.clear();
        self.flying = false;
        self.landing = false;
        self.blinking = false;
        self.bursting = false;
    }

    pub fn watch_view(
        &mut self,
        view: &Value,
        previous_phase: &str,
        reduced_motion: bool,
        dom_ready: bool,
        focus_inside: bool,
    ) -> Option<RatingEffect> {
        let phase = view_phase(view);
        if phase == "open" {
            if previous_phase != "open" {
                self.reset_to_question();
                return Some(RatingEffect::AfterPaint);
            }
            return None;
        }
        if self.stage == "question" {
            let response = view_response(view).unwrap_or_default();
            return Some(self.begin_answer(&response, reduced_motion, dom_ready, focus_inside));
        }
        None
    }

    pub fn begin_answer(
        &mut self,
        response: &str,
        reduced_motion: bool,
        dom_ready: bool,
        focus_inside: bool,
    ) -> RatingEffect {
        self.focus_undo_after_flight = focus_inside;
        self.picked = Some(response.to_string());
        if !dom_ready || reduced_motion {
            self.picked = Some(response.to_string());
            self.stage = "result".to_string();
            if self.focus_undo_after_flight {
                self.focus_undo_after_flight = false;
                self.focus_undo_pending = true;
                return RatingEffect::FocusUndo;
            }
            return RatingEffect::None;
        }
        self.stage = "picking".to_string();
        self.pending_timers.push(PICK_MS);
        RatingEffect::ScheduleFly(PICK_MS)
    }

    pub fn fly(
        &mut self,
        question_text: &str,
        question_left: f64,
        question_top: f64,
        row_left: f64,
        row_top: f64,
        root_client_left: f64,
        root_client_top: f64,
        has_root: bool,
    ) -> Option<GhostText> {
        if !has_root {
            return None;
        }
        self.stage = "result".to_string();
        self.flying = true;
        self.lane_intro = true;
        let ghost = GhostText {
            text: question_text.to_string(),
            left: question_left - row_left - root_client_left,
            top: question_top - row_top - root_client_top,
        };
        self.ghost = Some(ghost.clone());
        self.pending_timers.push(FLY_MS);
        Some(ghost)
    }

    pub fn after_fly_setup(&mut self) {
        self.lane_intro = false;
        if self.focus_undo_after_flight {
            self.focus_undo_after_flight = false;
            self.focus_undo_pending = true;
        }
    }

    pub fn take_focus_undo(&mut self) -> bool {
        std::mem::take(&mut self.focus_undo_pending)
    }

    pub fn land(&mut self) {
        self.flying = false;
        self.landing = true;
        self.bursting = true;
        self.pending_timers.push(LAND_CLASS_MS);
        self.pending_timers.push(BURST_MS);
        self.pending_timers.push(BLINK_AT_MS);
    }

    pub fn finish_landing_class(&mut self) {
        self.landing = false;
    }

    pub fn finish_burst(&mut self) {
        self.bursting = false;
    }

    pub fn start_blink(&mut self) {
        self.blinking = true;
        self.pending_timers.push(BLINK_CLASS_MS);
    }

    pub fn finish_blink(&mut self) {
        self.blinking = false;
    }

    pub fn clear_ghost(&mut self) {
        self.ghost = None;
    }

    pub fn reset_to_question(&mut self) {
        self.clear_answer();
        self.stage = "question".to_string();
        self.picked = None;
        self.lane_intro = false;
        self.ghost = None;
        self.focus_undo_after_flight = false;
        self.focus_undo_pending = false;
        self.entering = true;
    }

    pub fn choose(&self, view: &Value, response: &str, emit_select: impl FnOnce(String)) -> bool {
        if !self.armed || view_phase(view) != "open" {
            return false;
        }
        emit_select(response.to_string());
        true
    }

    pub fn undo(&self, view: &Value, emit_undo: impl FnOnce()) -> bool {
        if view_phase(view) != "pending" {
            return false;
        }
        emit_undo();
        true
    }

    pub fn on_keydown(
        &mut self,
        view: &Value,
        key: &str,
        current_index: Option<usize>,
        face_count: usize,
    ) -> SessionRatingKeyOutcome {
        let phase = view_phase(view);
        if key == "Escape" {
            if phase != "pending" {
                return SessionRatingKeyOutcome::default();
            }
            return SessionRatingKeyOutcome {
                prevented: true,
                stop_propagation: true,
                undo: true,
                focus_index: None,
            };
        }
        if phase != "open" {
            return SessionRatingKeyOutcome::default();
        }
        if key == "ArrowLeft" || key == "ArrowRight" {
            let delta = if key == "ArrowRight" { 1 } else { -1 };
            return SessionRatingKeyOutcome {
                prevented: true,
                stop_propagation: false,
                undo: false,
                focus_index: next_face_index(current_index, face_count, delta),
            };
        }
        SessionRatingKeyOutcome::default()
    }

    pub fn classes(&self, view: &Value, response: &str) -> Vec<String> {
        let mut classes = vec!["sr-face".to_string(), format!("sr-face--{response}")];
        if self.picked.as_deref() == Some(response) {
            classes.push("is-picked".into());
        }
        if self.chosen(view).as_deref() == Some(response) {
            classes.push("is-chosen".into());
        }
        classes
    }

    pub fn root_classes(&self) -> Vec<String> {
        let mut classes = vec!["sr-row".to_string()];
        if self.entering {
            classes.push("is-entering".into());
        }
        if self.flying {
            classes.push("is-flying".into());
        }
        if self.landing {
            classes.push("is-landing".into());
        }
        if self.blinking {
            classes.push("is-blinking".into());
        }
        if self.bursting {
            classes.push("is-bursting".into());
        }
        if self.lane_intro {
            classes.push("lane-intro".into());
        }
        classes
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum RatingEffect {
    None,
    AfterPaint,
    FocusUndo,
    ScheduleFly(f64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionRatingKeyOutcome {
    pub prevented: bool,
    pub stop_propagation: bool,
    pub undo: bool,
    pub focus_index: Option<usize>,
}

pub fn next_face_index(current: Option<usize>, count: usize, delta: i32) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let count_i = count as i32;
    let next = match current {
        None => if delta > 0 { 0 } else { count_i - 1 },
        Some(index) => (index as i32 + delta + count_i) % count_i,
    };
    Some(next as usize)
}

/// `track`: emits a rating telemetry event via the supplied callback.
pub fn track(event: &str, payload: &Value, emit: &mut dyn FnMut(&str, &Value)) {
    emit(event, payload);
}

/// `moveFocusToUndo`: returns focus target id for the undo button when visible.
pub fn move_focus_to_undo(can_undo: bool) -> Option<&'static str> {
    can_undo.then_some("session-rating-undo")
}

/// `faceButtons`: returns the ordered rating face button identifiers.
pub fn face_buttons() -> &'static [&'static str] {
    &["bad", "neutral", "good"]
}

/// `moveFocus`: shifts focus across the rating face buttons using `next_face_index`.
pub fn move_focus(current: Option<usize>, delta: i32) -> Option<usize> {
    next_face_index(current, face_buttons().len(), delta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn open_view() -> Value {
        json!({ "phase": "open", "appearanceId": "a1", "survey": "session" })
    }

    #[core::prelude::v1::test]
    fn exposes_response_faces_labels_and_sparks() {
        assert_eq!(RESPONSES, &["bad", "fine", "good"]);
        assert_eq!(eyes("bad").0, "M7.5 9.9L10.5 11.7 7.5 13.5");
        assert_eq!(eyes("good").1, "M13.3 13.3C13.3 9.1 16.7 9.1 16.7 13.3");
        assert_eq!(label_key("fine"), "conversation.sessionRatingFine");
        assert_eq!(label_for("good", Locale::En), "Good");
        let sparks = sparks();
        assert_eq!(sparks.len(), 10);
        assert_eq!(sparks[0].angle, "18deg");
        assert_eq!(sparks[0].distance, "-19px");
        assert!(sparks[1].dot);
        assert!(!sparks[0].dot);
    }

    #[core::prelude::v1::test]
    fn mount_emits_shown_once_and_arms_after_guard() {
        let view = open_view();
        let mut state = SessionRatingRowState::new(&view);
        assert_eq!(state.stage, "question");
        assert_eq!(state.schedule_mount(&view, true, true), None);
        assert!(state.shown_observer_attached);
        assert_eq!(state.on_intersect(&view, false), None);
        assert_eq!(state.on_intersect(&view, true).as_deref(), Some("a1"));
        assert_eq!(state.on_intersect(&view, true), None);
        assert!(!state.armed);
        state.on_entrance_guard();
        assert!(state.armed);
        state.on_after_paint();
        assert!(!state.entering);
        let mut no_observer = SessionRatingRowState::new(&view);
        assert_eq!(no_observer.schedule_mount(&view, false, true).as_deref(), Some("a1"));
        assert!(no_observer.shown_emitted);
        assert_eq!(no_observer.on_intersect(&view, true), None);
        no_observer.unmount();
        assert!(!no_observer.shown_emitted);
    }

    #[core::prelude::v1::test]
    fn answer_animation_and_reduced_motion_paths() {
        let view = open_view();
        let mut state = SessionRatingRowState::new(&view);
        state.on_entrance_guard();
        let effect = state.begin_answer("good", false, true, true);
        assert_eq!(effect, RatingEffect::ScheduleFly(PICK_MS));
        assert_eq!(state.stage, "picking");
        assert_eq!(state.picked.as_deref(), Some("good"));
        assert!(state.pending_timers.contains(&PICK_MS));
        let ghost = state.fly("Question", 10.0, 20.0, 5.0, 5.0, 2.0, 1.0, true).unwrap();
        assert_eq!(ghost.left, 3.0);
        assert_eq!(ghost.top, 14.0);
        assert_eq!(state.stage, "result");
        assert!(state.flying && state.lane_intro);
        state.after_fly_setup();
        assert!(!state.lane_intro);
        assert!(state.take_focus_undo());
        assert!(!state.take_focus_undo());
        state.land();
        assert!(!state.flying && state.landing && state.bursting);
        state.start_blink();
        assert!(state.blinking);
        state.finish_landing_class();
        state.finish_burst();
        state.finish_blink();
        assert!(!state.landing && !state.bursting && !state.blinking);
        state.clear_ghost();
        assert_eq!(state.ghost, None);

        let mut reduced = SessionRatingRowState::new(&view);
        let effect = reduced.begin_answer("bad", true, true, true);
        assert_eq!(effect, RatingEffect::FocusUndo);
        assert_eq!(reduced.stage, "result");
        assert!(reduced.take_focus_undo());
        let mut no_dom = SessionRatingRowState::new(&view);
        assert_eq!(no_dom.begin_answer("fine", false, false, false), RatingEffect::None);
        assert_eq!(no_dom.stage, "result");
        assert_eq!(no_dom.fly("q", 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, false), None);
    }

    #[core::prelude::v1::test]
    fn watch_view_resets_and_starts_answers() {
        let open = open_view();
        let pending = json!({ "phase": "pending", "appearanceId": "a1", "response": "good", "survey": "session" });
        let mut state = SessionRatingRowState::new(&pending);
        assert_eq!(state.stage, "result");
        assert_eq!(state.picked.as_deref(), Some("good"));
        assert_eq!(state.chosen(&pending).as_deref(), Some("good"));
        assert_eq!(state.chosen(&open), None);
        assert_eq!(state.watch_view(&open, "pending", false, true, false), Some(RatingEffect::AfterPaint));
        assert_eq!(state.stage, "question");
        assert!(state.entering);
        state.on_after_paint();
        let effect = state.watch_view(&pending, "open", false, true, false);
        assert_eq!(effect, Some(RatingEffect::ScheduleFly(PICK_MS)));
        let response = state.watch_view(&json!({ "phase": "thanks", "response": "fine" }), "pending", true, true, false);
        assert_eq!(response, None);
    }

    #[core::prelude::v1::test]
    fn choose_requires_armed_and_undo_requires_pending() {
        let open = open_view();
        let mut state = SessionRatingRowState::new(&open);
        let mut chosen = None;
        assert!(!state.choose(&open, "good", |value| chosen = Some(value)));
        state.on_entrance_guard();
        assert!(state.choose(&open, "good", |value| chosen = Some(value)));
        assert_eq!(chosen.as_deref(), Some("good"));
        let pending = json!({ "phase": "pending", "response": "good" });
        assert!(!state.choose(&pending, "good", |_| panic!("pending cannot choose")));
        let mut undone = false;
        assert!(!state.undo(&open, || undone = true));
        assert!(state.undo(&pending, || undone = true));
        assert!(undone);
    }

    #[core::prelude::v1::test]
    fn keyboard_navigation_and_classes_reflect_state() {
        let open = open_view();
        let pending = json!({ "phase": "pending", "response": "good" });
        let mut state = SessionRatingRowState::new(&open);
        assert_eq!(next_face_index(None, 3, 1), Some(0));
        assert_eq!(next_face_index(None, 3, -1), Some(2));
        assert_eq!(next_face_index(Some(2), 3, 1), Some(0));
        assert_eq!(next_face_index(Some(0), 3, -1), Some(2));
        assert_eq!(next_face_index(None, 0, 1), None);
        let right = state.on_keydown(&open, "ArrowRight", None, 3);
        assert!(right.prevented);
        assert_eq!(right.focus_index, Some(0));
        let left = state.on_keydown(&open, "ArrowLeft", Some(0), 3);
        assert_eq!(left.focus_index, Some(2));
        let escape = state.on_keydown(&pending, "Escape", None, 3);
        assert!(escape.prevented && escape.stop_propagation && escape.undo);
        assert_eq!(state.on_keydown(&open, "Escape", None, 3), SessionRatingKeyOutcome::default());
        assert_eq!(state.on_keydown(&open, "Enter", None, 3), SessionRatingKeyOutcome::default());
        assert_eq!(state.on_keydown(&pending, "ArrowRight", None, 3), SessionRatingKeyOutcome::default());
        state.begin_answer("good", true, true, false);
        assert_eq!(state.classes(&open, "good"), vec!["sr-face", "sr-face--good", "is-picked"]);
        assert!(state.root_classes().contains(&"is-entering".to_string()));
        state.reset_to_question();
        assert_eq!(state.stage, "question");
        assert_eq!(state.picked, None);
        assert!(state.entering);
    }
}
