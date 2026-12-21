//! Port of packages/product/src/provider-models/common/types.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const TS_SOURCE: &str = "packages/product/src/provider-models/common/types.ts";

pub const FETCH_MODELS_TIMEOUT_MS: u64 = 15_000;
pub const FETCH_MODELS_MAX_TIMEOUT_MS: u64 = 30_000;
pub const FETCH_MODELS_MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedProviderModel {
    pub id: String,
    pub owned_by: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchModelsErrorKind {
    Auth,
    NotFound,
    Network,
    Timeout,
    Parse,
    Http,
    TooLarge,
}

impl FetchModelsErrorKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            FetchModelsErrorKind::Auth => "auth",
            FetchModelsErrorKind::NotFound => "notFound",
            FetchModelsErrorKind::Network => "network",
            FetchModelsErrorKind::Timeout => "timeout",
            FetchModelsErrorKind::Parse => "parse",
            FetchModelsErrorKind::Http => "http",
            FetchModelsErrorKind::TooLarge => "tooLarge",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchProviderModelsResult {
    Ok { models: Vec<FetchedProviderModel> },
    Err { kind: FetchModelsErrorKind, status: Option<u16>, detail: Option<String> },
}

#[derive(Clone, Debug)]
pub struct FetchProviderModelsInput {
    pub r#type: String,
    pub base_url: String,
    pub api_key: Option<String>,
    pub provider_id: Option<String>,
    pub headers: Vec<(String, String)>,
    pub timeout_ms: Option<u64>,
}