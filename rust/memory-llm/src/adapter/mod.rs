pub mod registry;

use crate::types::EngineError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AdapterTier {
    Core,
    Language,
    Task,
}

impl Default for AdapterTier {
    fn default() -> Self {
        Self::Task
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdapterManifest {
    pub slot: String,
    pub version: String,
    pub path: String,
    pub base_model_sha256: String,
    pub tokenizer_sha256: String,
    pub schema_version: u32,
    #[serde(default)]
    pub tier: AdapterTier,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub active_vocab: Option<String>,
    #[serde(default = "default_temp")]
    pub temperature_scale: String,
    #[serde(default)]
    pub upstream_id: Option<usize>,
    #[serde(default = "default_scale")]
    pub scale: String,
}

fn default_temp() -> String {
    "1.0".to_string()
}

fn default_scale() -> String {
    "1.0".to_string()
}

impl AdapterManifest {
    pub fn validate_compatibility(
        &self,
        expected_base_sha: &str,
        expected_tokenizer_sha: &str,
        expected_schema_version: u32,
    ) -> Result<(), EngineError> {
        if self.base_model_sha256 != expected_base_sha {
            return Err(EngineError::Adapter(format!(
                "stale adapter {}: base_model_sha256 mismatch (got {}, expected {})",
                self.version, self.base_model_sha256, expected_base_sha
            )));
        }
        if self.tier != AdapterTier::Language && self.tokenizer_sha256 != expected_tokenizer_sha {
            return Err(EngineError::Adapter(format!(
                "stale adapter {}: tokenizer_sha256 mismatch",
                self.version
            )));
        }
        if self.schema_version != expected_schema_version {
            return Err(EngineError::Adapter(format!(
                "stale adapter {}: schema_version {} != {}",
                self.version, self.schema_version, expected_schema_version
            )));
        }
        Ok(())
    }
}
