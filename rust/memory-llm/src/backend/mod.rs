pub mod process;

use self::process::ManagedLlamaProcess;
use crate::mode_decide::calibration::softmax_scaled;
use crate::mode_decide::{argmax, extract_option_logits, format_spark_no_think, OPTION_LETTERS};
use crate::mode_edit::{constrain_source_refs_schema, sanitize_boundary_tags, verify_value_grounding};
use crate::types::{
    DecisionAnswer, DecisionQuestion, EngineError, ShortEditRequest, ShortEditResponse, TaskSlot,
};
use serde_json::{json, Value};
use std::future::Future;
use std::time::Duration;

pub trait EdgeCoProcessorBackend: Send + Sync {
    fn model_name(&self) -> &str;
    fn upstream_url(&self) -> &str;
    fn dspark_enabled(&self) -> bool;
    fn temperature_scale(&self) -> f32;
    fn is_managed(&self) -> bool;
    fn upstream_running(&self) -> impl Future<Output = bool> + Send;
    fn upstream_pid(&self) -> impl Future<Output = Option<u32>> + Send;
    fn decide(
        &self,
        slot: &TaskSlot,
        state: &str,
        questions: &[DecisionQuestion],
    ) -> impl Future<Output = Result<Vec<DecisionAnswer>, EngineError>> + Send;
    fn edit_short(
        &self,
        slot: &TaskSlot,
        req: &ShortEditRequest,
    ) -> impl Future<Output = Result<ShortEditResponse, EngineError>> + Send;
    fn reset_lora_adapters(&self) -> impl Future<Output = Result<(), EngineError>> + Send;
    fn apply_lora_adapter(
        &self,
        id: usize,
        scale: f32,
    ) -> impl Future<Output = Result<(), EngineError>> + Send;
    fn unload(&self) -> impl Future<Output = Result<(), EngineError>> + Send;
}

#[derive(Clone)]
pub struct LlamaServerConfig {
    pub upstream_url: String,
    pub model_name: String,
    pub dspark_enabled: bool,
    pub decide_timeout: Duration,
    pub edit_timeout: Duration,
    pub temperature_scale: f32,
    pub debias_noul: bool,
}

#[derive(Clone)]
pub struct LlamaServerBackend {
    client: reqwest::Client,
    cfg: LlamaServerConfig,
    managed: Option<ManagedLlamaProcess>,
}

impl LlamaServerBackend {
    pub fn new(cfg: LlamaServerConfig, managed: Option<ManagedLlamaProcess>) -> Result<Self, EngineError> {
        let client = reqwest::Client::builder().build()?;
        Ok(Self { client, cfg, managed })
    }

    pub async fn ensure_ready(&self) -> Result<(), EngineError> {
        if let Some(proc) = &self.managed {
            proc.ensure_started().await?;
        }
        Ok(())
    }

    pub async fn stop_if_idle(&self, idle_unload: Duration) -> Result<bool, EngineError> {
        if let Some(proc) = &self.managed {
            return proc.stop_if_idle(idle_unload).await;
        }
        Ok(false)
    }

    async fn post_completion_logits(
        &self,
        system: &str,
        user: &str,
        labels: &[&str],
    ) -> Result<Vec<f32>, EngineError> {
        self.ensure_ready().await?;
        let prompt = format_spark_no_think(system, user);
        let url = format!("{}/completion", self.cfg.upstream_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .timeout(self.cfg.decide_timeout)
            .json(&json!({
                "prompt": prompt,
                "n_predict": 1,
                "temperature": 0,
                "n_probs": (labels.len() * 8).max(64),
                "cache_prompt": true
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(EngineError::Upstream(format!(
                "/completion returned {}",
                resp.status()
            )));
        }
        let body: Value = resp.json().await?;
        Ok(extract_option_logits(&body, labels))
    }

    async fn decide_one(
        &self,
        state: &str,
        question: &DecisionQuestion,
    ) -> Result<DecisionAnswer, EngineError> {
        match question {
            DecisionQuestion::Noul {
                id,
                prompt,
                false_label,
                true_label,
            } => {
                let f_tok = false_label.as_deref().unwrap_or("No");
                let t_tok = true_label.as_deref().unwrap_or("Yes");
                let fwd = self
                    .post_completion_logits(
                        &format!("Binary classifier. Output {t_tok} or {f_tok} only."),
                        &format!("{state}\n{prompt}\nAnswer {t_tok} or {f_tok}."),
                        &[f_tok, t_tok],
                    )
                    .await?;
                let combined = if self.cfg.debias_noul {
                    let rev = self
                        .post_completion_logits(
                            &format!("Binary classifier. Output {f_tok} or {t_tok} only."),
                            &format!("{state}\n{prompt}\nAnswer {f_tok} or {t_tok}."),
                            &[f_tok, t_tok],
                        )
                        .await?;
                    vec![0.5 * (fwd[0] + rev[0]), 0.5 * (fwd[1] + rev[1])]
                } else {
                    fwd
                };
                let probs = softmax_scaled(&combined, self.cfg.temperature_scale);
                let sel = argmax(&probs)?;
                Ok(DecisionAnswer {
                    id: id.clone(),
                    expected_score: Some(probs[1]),
                    confidence: probs[sel],
                    probs,
                    selected: Some(sel),
                })
            }
            DecisionQuestion::Choice {
                id,
                prompt,
                options,
            } => {
                if options.is_empty() || options.len() > OPTION_LETTERS.len() {
                    return Err(EngineError::InvalidRequest(format!(
                        "choice '{id}' options must be 1..{}",
                        OPTION_LETTERS.len()
                    )));
                }
                let labels = &OPTION_LETTERS[..options.len()];
                let opts = options
                    .iter()
                    .enumerate()
                    .map(|(i, o)| format!("{}) {}", labels[i], o))
                    .collect::<Vec<_>>()
                    .join("\n");
                let joined = labels.join(", ");
                let logits = self
                    .post_completion_logits(
                        &format!("Classifier. Output exactly one letter: {joined}."),
                        &format!("{state}\n{prompt}\n{opts}\nAnswer with {joined} only."),
                        labels,
                    )
                    .await?;
                let probs = softmax_scaled(&logits, self.cfg.temperature_scale);
                let sel = argmax(&probs)?;
                Ok(DecisionAnswer {
                    id: id.clone(),
                    confidence: probs[sel],
                    probs,
                    selected: Some(sel),
                    expected_score: None,
                })
            }
            DecisionQuestion::Score { id, prompt, levels } => {
                if levels.is_empty() || levels.len() > OPTION_LETTERS.len() {
                    return Err(EngineError::InvalidRequest(format!(
                        "score '{id}' levels must be 1..{}",
                        OPTION_LETTERS.len()
                    )));
                }
                let labels = &OPTION_LETTERS[..levels.len()];
                let lvls = levels
                    .iter()
                    .enumerate()
                    .map(|(i, o)| format!("{}) {}", labels[i], o))
                    .collect::<Vec<_>>()
                    .join("\n");
                let joined = labels.join(", ");
                let logits = self
                    .post_completion_logits(
                        &format!("Scorer. Output exactly one letter: {joined}."),
                        &format!("{state}\n{prompt}\n{lvls}\nAnswer with {joined} only."),
                        labels,
                    )
                    .await?;
                let probs = softmax_scaled(&logits, self.cfg.temperature_scale);
                let sel = argmax(&probs)?;
                let expected: f32 = probs
                    .iter()
                    .enumerate()
                    .map(|(i, p)| *p * (i as f32))
                    .sum();
                Ok(DecisionAnswer {
                    id: id.clone(),
                    confidence: probs[sel],
                    probs,
                    selected: Some(sel),
                    expected_score: Some(expected),
                })
            }
        }
    }
}

impl EdgeCoProcessorBackend for LlamaServerBackend {
    fn model_name(&self) -> &str {
        &self.cfg.model_name
    }

    fn upstream_url(&self) -> &str {
        &self.cfg.upstream_url
    }

    fn dspark_enabled(&self) -> bool {
        self.cfg.dspark_enabled
    }

    fn temperature_scale(&self) -> f32 {
        self.cfg.temperature_scale
    }

    fn is_managed(&self) -> bool {
        self.managed.is_some()
    }

    async fn upstream_running(&self) -> bool {
        if let Some(proc) = &self.managed {
            proc.is_running().await
        } else {
            true
        }
    }

    async fn upstream_pid(&self) -> Option<u32> {
        if let Some(proc) = &self.managed {
            proc.pid().await
        } else {
            None
        }
    }

    async fn decide(
        &self,
        _slot: &TaskSlot,
        state: &str,
        questions: &[DecisionQuestion],
    ) -> Result<Vec<DecisionAnswer>, EngineError> {
        let mut answers = Vec::with_capacity(questions.len());
        for q in questions {
            answers.push(self.decide_one(state, q).await?);
        }
        Ok(answers)
    }

    async fn edit_short(
        &self,
        _slot: &TaskSlot,
        req: &ShortEditRequest,
    ) -> Result<ShortEditResponse, EngineError> {
        self.ensure_ready().await?;
        let effective_schema =
            constrain_source_refs_schema(&req.schema, req.allowed_source_refs.as_deref());
        let url = format!(
            "{}/v1/chat/completions",
            self.cfg.upstream_url.trim_end_matches('/')
        );
        let resp = self
            .client
            .post(&url)
            .timeout(self.cfg.edit_timeout)
            .json(&json!({
                "model": self.cfg.model_name,
                "messages": [
                    { "role": "system", "content": sanitize_boundary_tags(&req.system) },
                    { "role": "user", "content": sanitize_boundary_tags(&format!("{}\n{}", req.state, req.prompt)) }
                ],
                "temperature": req.temperature.unwrap_or(0.0),
                "max_tokens": req.max_tokens.unwrap_or(256).min(1024),
                "chat_template_kwargs": { "enable_thinking": false },
                "response_format": {
                    "type": "json_schema",
                    "json_schema": {
                        "name": req.schema_name.as_deref().unwrap_or("edge_edit"),
                        "strict": true,
                        "schema": effective_schema
                    }
                }
            }))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(EngineError::Upstream(format!(
                "/v1/chat/completions returned {}",
                resp.status()
            )));
        }
        let body: Value = resp.json().await?;
        let content = body["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let value: Value = serde_json::from_str(&content)?;
        let (verified_source_refs, rejected_source_refs) =
            verify_value_grounding(&value, req.allowed_source_refs.as_deref())?;
        Ok(ShortEditResponse {
            content,
            value,
            verified_source_refs,
            rejected_source_refs,
        })
    }

    async fn reset_lora_adapters(&self) -> Result<(), EngineError> {
        let get_url = format!("{}/lora-adapters", self.cfg.upstream_url.trim_end_matches('/'));
        let resp = self.client.get(&get_url).timeout(Duration::from_secs(5)).send().await?;
        if !resp.status().is_success() {
            return Ok(());
        }
        let list: Value = resp.json().await?;
        let Some(items) = list.as_array() else {
            return Ok(());
        };
        if items.is_empty() {
            return Ok(());
        }
        let updates: Vec<Value> = items
            .iter()
            .filter_map(|item| item.get("id").and_then(|v| v.as_u64()))
            .map(|id| json!({ "id": id, "scale": 0.0 }))
            .collect();
        if updates.is_empty() {
            return Ok(());
        }
        let _ = self
            .client
            .post(&get_url)
            .timeout(Duration::from_secs(5))
            .json(&updates)
            .send()
            .await?;
        Ok(())
    }

    async fn apply_lora_adapter(&self, id: usize, scale: f32) -> Result<(), EngineError> {
        let url = format!("{}/lora-adapters", self.cfg.upstream_url.trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .timeout(Duration::from_secs(5))
            .json(&json!([{ "id": id, "scale": scale }]))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(EngineError::Adapter(format!(
                "POST /lora-adapters returned {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn unload(&self) -> Result<(), EngineError> {
        if let Some(proc) = &self.managed {
            proc.stop().await?;
        }
        Ok(())
    }
}
