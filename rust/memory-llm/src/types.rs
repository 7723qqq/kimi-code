use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskSlot {
    Memory,
    MicroReview,
    ThoughtEdit,
    #[serde(untagged)]
    ProjectStyle(String),
}

impl TaskSlot {
    pub fn key(&self) -> String {
        match self {
            TaskSlot::Memory => "memory".to_string(),
            TaskSlot::MicroReview => "micro-review".to_string(),
            TaskSlot::ThoughtEdit => "thought-edit".to_string(),
            TaskSlot::ProjectStyle(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DecisionQuestion {
    Noul {
        id: String,
        prompt: String,
        #[serde(default, alias = "falseLabel")]
        false_label: Option<String>,
        #[serde(default, alias = "trueLabel")]
        true_label: Option<String>,
    },
    Choice {
        id: String,
        prompt: String,
        options: Vec<String>,
    },
    Score {
        id: String,
        prompt: String,
        levels: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecisionAnswer {
    pub id: String,
    pub probs: Vec<f32>,
    pub selected: Option<usize>,
    pub expected_score: Option<f32>,
    pub confidence: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideRequest {
    pub slot: TaskSlot,
    pub state: String,
    pub questions: Vec<DecisionQuestion>,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DecideResponse {
    pub answers: Vec<DecisionAnswer>,
    pub model: String,
    pub temperature_scale: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortEditRequest {
    pub slot: TaskSlot,
    pub system: String,
    pub state: String,
    pub prompt: String,
    pub schema: Value,
    #[serde(default)]
    pub schema_name: Option<String>,
    #[serde(default)]
    pub allowed_source_refs: Option<Vec<String>>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub session_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortEditResponse {
    pub content: String,
    pub value: Value,
    pub verified_source_refs: Vec<String>,
    pub rejected_source_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelRequest {
    pub texts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DistillRequest {
    pub state: String,
    pub allowed_source_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileRequest {
    pub existing_atom: String,
    pub candidate_atom: String,
    #[serde(default)]
    pub allowed_source_refs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRequest {
    pub diff: String,
    pub allowed_source_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThoughtEditRequest {
    pub trace: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SidecarState {
    Unloaded,
    Idle,
    ForegroundBusy,
    Consolidating,
    ShadowEval,
    HotSwapping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub state: SidecarState,
    pub model: String,
    pub upstream_url: String,
    pub managed: bool,
    pub upstream_running: bool,
    pub upstream_pid: Option<u32>,
    pub dspark_enabled: bool,
    pub queue_depth: usize,
    pub queue_capacity: usize,
    pub active_adapters: Vec<String>,
    pub temperature_scale: f32,
}

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("upstream error: {0}")]
    Upstream(String),
    #[error("ungrounded sourceRefs: {0}")]
    Ungrounded(String),
    #[error("adapter error: {0}")]
    Adapter(String),
    #[error("queue full (capacity {0})")]
    QueueFull(usize),
    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
