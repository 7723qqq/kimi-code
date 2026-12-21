//! Port of packages/product/src/session-rating/common/types.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/session-rating/common/types.ts";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurveyKind {
    Session,
    LongContext,
}

impl SurveyKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            SurveyKind::Session => "session",
            SurveyKind::LongContext => "long_context",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RatingResponse {
    Bad,
    Fine,
    Good,
}

impl RatingResponse {
    pub fn as_str(&self) -> &'static str {
        match self {
            RatingResponse::Bad => "bad",
            RatingResponse::Fine => "fine",
            RatingResponse::Good => "good",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurveyResponse {
    Rating(RatingResponse),
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurveyEventType {
    Appeared,
    Responded,
    Abandoned,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingOffer {
    pub appearance_id: String,
    pub survey: SurveyKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurveyAppearance {
    pub appearance_id: String,
    pub survey: SurveyKind,
    pub appearance_index: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RatingReport {
    Shown { appearance_id: String },
    Abandon { appearance_id: String },
    Respond { appearance_id: String, response: SurveyResponse },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RatingTrackContext {
    pub session_id: String,
}