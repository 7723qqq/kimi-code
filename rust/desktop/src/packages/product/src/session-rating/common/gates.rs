//! Port of `packages/product/src/session-rating/common/gates.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::product::src::session_rating::common::survey_popup_config::SurveyPopupConfig;
use crate::packages::product::src::session_rating::common::types::SurveyKind;

pub const TS_SOURCE: &str = "packages/product/src/session-rating/common/gates.ts";
pub const TS_LINES: usize = 141;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurveyGateSkipReason {
    MountRollConsumed,
    MountSurveyShown,
    TurnInProgress,
    FeatureDisabled,
    TelemetryDisabled,
    ModelGated,
    Warmup,
    Pacing,
    ThresholdInvalid,
    BelowThreshold,
    SampledOut,
    GlobalCooldown,
}
impl SurveyGateSkipReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MountRollConsumed => "mount-roll-consumed",
            Self::MountSurveyShown => "mount-survey-shown",
            Self::TurnInProgress => "turn-in-progress",
            Self::FeatureDisabled => "feature-disabled",
            Self::TelemetryDisabled => "telemetry-disabled",
            Self::ModelGated => "model-gated",
            Self::Warmup => "warmup",
            Self::Pacing => "pacing",
            Self::ThresholdInvalid => "threshold-invalid",
            Self::BelowThreshold => "below-threshold",
            Self::SampledOut => "sampled-out",
            Self::GlobalCooldown => "global-cooldown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SharedArmGateInput {
    pub turn_in_progress: bool,
    pub feedback_survey_disabled: bool,
    pub telemetry_disabled: bool,
    pub kfc_model_id: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SessionArmGateInput {
    pub shared: SharedArmGateInput,
    pub mounted_for_ms: f64,
    pub user_turns_since_mount: f64,
    pub ms_since_last_shown: Option<f64>,
    pub user_turns_since_last_shown: Option<f64>,
    pub sample: f64,
    pub ms_since_global_last_shown: Option<f64>,
}

pub struct LongContextArmGateInput {
    pub shared: SharedArmGateInput,
    pub cumulative_tokens: Option<f64>,
    pub virtual_context_tokens: f64,
    pub mount_roll_consumed: bool,
    pub mount_survey_shown: bool,
    pub ms_since_global_last_shown: Option<f64>,
    pub draw_mount_roll: Box<dyn FnMut() -> f64>,
}

pub struct SurveyGateInput {
    pub session: SessionArmGateInput,
    pub long_context: LongContextArmGateInput,
    pub config: SurveyPopupConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurveyGateVerdict {
    pub show: bool,
    pub survey: Option<SurveyKind>,
    pub reason: Option<SurveyGateSkipReason>,
    pub long_context_roll_consumed: Option<bool>,
}

impl SurveyGateVerdict {
    fn shown(survey: SurveyKind, roll: Option<bool>) -> Self {
        Self { show: true, survey: Some(survey), reason: None, long_context_roll_consumed: roll }
    }
    fn skipped(reason: SurveyGateSkipReason, roll: Option<bool>) -> Self {
        Self { show: false, survey: None, reason: Some(reason), long_context_roll_consumed: roll }
    }
}

fn model_gate_passes(on_for_models: &[String], kfc_model_id: Option<&str>) -> bool {
    if on_for_models.is_empty() { return false; }
    if on_for_models.iter().any(|m| m == "*") { return true; }
    match kfc_model_id {
        Some(id) => on_for_models.iter().any(|m| m == id),
        None => false,
    }
}

fn shared_skip_reason(input: &SharedArmGateInput, config: &SurveyPopupConfig) -> Option<SurveyGateSkipReason> {
    if input.turn_in_progress { return Some(SurveyGateSkipReason::TurnInProgress); }
    if input.feedback_survey_disabled { return Some(SurveyGateSkipReason::FeatureDisabled); }
    if input.telemetry_disabled { return Some(SurveyGateSkipReason::TelemetryDisabled); }
    if !model_gate_passes(&config.on_for_models, input.kfc_model_id.as_deref()) {
        return Some(SurveyGateSkipReason::ModelGated);
    }
    None
}

fn evaluate_session_arm(session: &SessionArmGateInput, config: &SurveyPopupConfig) -> SurveyGateVerdict {
    if let Some(shared) = shared_skip_reason(&session.shared, config) {
        return SurveyGateVerdict::skipped(shared, None);
    }
    if session.ms_since_last_shown.is_none() {
        if session.mounted_for_ms < config.min_time_before_feedback_ms
            || session.user_turns_since_mount < config.min_user_turns_before_feedback as f64
        {
            return SurveyGateVerdict::skipped(SurveyGateSkipReason::Warmup, None);
        }
    } else if session.ms_since_last_shown.unwrap_or(0.0) < config.min_time_between_feedback_ms
        || session.user_turns_since_last_shown.unwrap_or(0.0) < config.min_user_turns_between_feedback as f64
    {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::Pacing, None);
    }
    if session.sample >= config.probability {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::SampledOut, None);
    }
    if let Some(global) = session.ms_since_global_last_shown {
        if global < config.min_time_between_global_feedback_ms {
            return SurveyGateVerdict::skipped(SurveyGateSkipReason::GlobalCooldown, None);
        }
    }
    SurveyGateVerdict::shown(SurveyKind::Session, None)
}

pub fn evaluate_long_context_arm(input: &mut SurveyGateInput) -> SurveyGateVerdict {
    if input.long_context.mount_survey_shown {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::MountSurveyShown, None);
    }
    if input.long_context.mount_roll_consumed {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::MountRollConsumed, None);
    }
    if let Some(shared) = shared_skip_reason(&input.long_context.shared, &input.config) {
        return SurveyGateVerdict::skipped(shared, None);
    }
    if !(input.config.long_context_survey_threshold > 0.0) {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::ThresholdInvalid, None);
    }
    let counter = if input.config.long_context_trigger_mode == "cumulative" {
        input.long_context.cumulative_tokens
    } else {
        Some(input.long_context.virtual_context_tokens)
    };
    let threshold = input.config.long_context_survey_threshold;
    match counter {
        Some(value) if value >= threshold => {}
        _ => return SurveyGateVerdict::skipped(SurveyGateSkipReason::BelowThreshold, None),
    }
    if let Some(global) = input.long_context.ms_since_global_last_shown {
        if global < input.config.min_time_between_global_feedback_ms {
            return SurveyGateVerdict::skipped(SurveyGateSkipReason::GlobalCooldown, None);
        }
    }
    let roll = (input.long_context.draw_mount_roll)();
    if roll >= input.config.long_context_probability {
        return SurveyGateVerdict::skipped(SurveyGateSkipReason::SampledOut, Some(true));
    }
    SurveyGateVerdict::shown(SurveyKind::LongContext, Some(true))
}

pub fn evaluate_survey_gate(input: &mut SurveyGateInput) -> SurveyGateVerdict {
    let long_context = evaluate_long_context_arm(input);
    if long_context.show { return long_context; }
    let mut session = evaluate_session_arm(&input.session, &input.config);
    if long_context.long_context_roll_consumed == Some(true) {
        session.long_context_roll_consumed = Some(true);
    }
    session
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::product::src::session_rating::common::survey_popup_config::default_survey_popup_config;

    fn shared() -> SharedArmGateInput {
        SharedArmGateInput { turn_in_progress: false, feedback_survey_disabled: false, telemetry_disabled: false, kfc_model_id: Some("m".into()) }
    }
    fn base_input(roll: Box<dyn FnMut() -> f64>) -> SurveyGateInput {
        SurveyGateInput {
            session: SessionArmGateInput { shared: shared(), mounted_for_ms: 1_000_000.0, user_turns_since_mount: 9.0, ms_since_last_shown: None, user_turns_since_last_shown: None, sample: 0.001, ms_since_global_last_shown: Some(200_000_000.0) },
            long_context: LongContextArmGateInput { shared: shared(), cumulative_tokens: Some(300_000.0), virtual_context_tokens: 250_000.0, mount_roll_consumed: false, mount_survey_shown: false, ms_since_global_last_shown: Some(200_000_000.0), draw_mount_roll: roll },
            config: default_survey_popup_config(),
        }
    }

    #[core::prelude::v1::test]
    fn shared_gates_follow_order() {
        let mut input = base_input(Box::new(|| 0.1));
        input.long_context.shared.turn_in_progress = true;
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::TurnInProgress));
        input.long_context.shared.turn_in_progress = false;
        input.long_context.shared.feedback_survey_disabled = true;
        assert_eq!(evaluate_long_context_arm(&mut input).reason, Some(SurveyGateSkipReason::FeatureDisabled));
        input.long_context.shared.feedback_survey_disabled = false;
        input.config.on_for_models = vec!["m".into()];
        input.long_context.shared.kfc_model_id = None;
        assert_eq!(evaluate_long_context_arm(&mut input).reason, Some(SurveyGateSkipReason::ModelGated));
    }

    #[core::prelude::v1::test]
    fn long_context_threshold_mode_and_roll_scope() {
        let mut input = base_input(Box::new(|| 0.9));
        input.config.long_context_trigger_mode = "cumulative".into();
        input.long_context.cumulative_tokens = Some(10.0);
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::BelowThreshold));
        assert_eq!(verdict.long_context_roll_consumed, None);
        input.long_context.cumulative_tokens = Some(300_000.0);
        input.config.min_time_between_global_feedback_ms = 500_000_000.0;
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::GlobalCooldown));
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::GlobalCooldown));
        input.config.min_time_between_global_feedback_ms = 1.0;
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::SampledOut));
        assert_eq!(verdict.long_context_roll_consumed, Some(true));

        let called = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let called_ref = called.clone();
        let mut input = base_input(Box::new(move || { called_ref.set(called_ref.get() + 1); 0.1 }));
        input.config.long_context_survey_threshold = 0.0;
        assert_eq!(evaluate_long_context_arm(&mut input).reason, Some(SurveyGateSkipReason::ThresholdInvalid));
        let verdict = evaluate_long_context_arm(&mut input);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::ThresholdInvalid));
        input.config.long_context_survey_threshold = 100.0;
        input.long_context.mount_survey_shown = true;
        assert_eq!(evaluate_long_context_arm(&mut input).reason, Some(SurveyGateSkipReason::MountSurveyShown));
        input.long_context.mount_survey_shown = false;
        input.long_context.mount_roll_consumed = true;
        assert_eq!(evaluate_long_context_arm(&mut input).reason, Some(SurveyGateSkipReason::MountRollConsumed));
        assert_eq!(called.get(), 0);
        let mut input = base_input(Box::new(|| 0.1));
        let verdict = evaluate_survey_gate(&mut input);
        assert!(verdict.show);
        assert_eq!(verdict.survey, Some(SurveyKind::LongContext));
        assert_eq!(verdict.long_context_roll_consumed, Some(true));
    }

    #[core::prelude::v1::test]
    fn session_warmup_pacing_and_sampling() {
        let mut input = base_input(Box::new(|| 0.9));
        input.long_context.virtual_context_tokens = 1.0;
        input.session.shared.turn_in_progress = true;
        let verdict = evaluate_survey_gate(&mut input);
        assert!(!verdict.show);
        assert_eq!(verdict.reason, Some(SurveyGateSkipReason::TurnInProgress));
        assert_eq!(verdict.long_context_roll_consumed, None);
        input.session.shared.turn_in_progress = false;
        input.session.user_turns_since_mount = 1.0;
        assert_eq!(evaluate_survey_gate(&mut input).reason, Some(SurveyGateSkipReason::Warmup));
        input.session.user_turns_since_mount = 9.0;
        input.session.ms_since_last_shown = Some(10.0);
        assert_eq!(evaluate_survey_gate(&mut input).reason, Some(SurveyGateSkipReason::Pacing));
        input.session.ms_since_last_shown = None;
        input.session.sample = 0.01;
        assert_eq!(evaluate_survey_gate(&mut input).reason, Some(SurveyGateSkipReason::SampledOut));
        input.session.sample = 0.0;
        input.session.ms_since_global_last_shown = Some(0.0);
        assert_eq!(evaluate_survey_gate(&mut input).reason, Some(SurveyGateSkipReason::GlobalCooldown));
        input.session.ms_since_global_last_shown = None;
        let verdict = evaluate_survey_gate(&mut input);
        assert!(verdict.show);
        assert_eq!(verdict.survey, Some(SurveyKind::Session));
        assert_eq!(verdict.long_context_roll_consumed, None);
    }
}
