use crate::adapter::AdapterManifest;
use crate::backend::EdgeCoProcessorBackend;
use crate::mode_decide::calibration::softmax_scaled;
use crate::mode_decide::{argmax, OPTION_LETTERS, SPARK_BOS, SPARK_EOS};
use crate::mode_edit::gbnf::json_schema_to_gbnf;
use crate::mode_edit::{constrain_source_refs_schema, verify_value_grounding};
use crate::types::{
    DecisionAnswer, DecisionQuestion, EngineError, ShortEditRequest, ShortEditResponse, TaskSlot,
};
use serde_json::Value;
use spark_cuda::engine::{GenerateOptions, PromptSegment, SparkEngine};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct SparkCudaConfig {
    pub model_path: PathBuf,
    pub draft_model_path: PathBuf,
    pub tokenizer_path: PathBuf,
    pub context_size: usize,
    pub model_name: String,
    pub temperature_scale: f32,
    pub debias_noul: bool,
}

struct SparkCudaState {
    engine: Option<SparkEngine>,
    loaded_paths: HashMap<String, String>,
    last_used: Instant,
}

#[derive(Clone)]
pub struct SparkCudaBackend {
    cfg: Arc<SparkCudaConfig>,
    inner: Arc<Mutex<SparkCudaState>>,
}

fn build_spark_segments<'a>(
    system: &'a str,
    user_parts: &[&'a str],
) -> Vec<PromptSegment<'a>> {
    let mut segs = Vec::with_capacity(user_parts.len() + 9);
    segs.push(PromptSegment::Control(SPARK_BOS));
    segs.push(PromptSegment::Control("<|System|>"));
    segs.push(PromptSegment::Literal("\nyou are a helpful assistant.\n\n"));
    segs.push(PromptSegment::Literal(system));
    segs.push(PromptSegment::Control(SPARK_EOS));
    segs.push(PromptSegment::Control(SPARK_BOS));
    segs.push(PromptSegment::Control("<|User|>"));
    for part in user_parts {
        segs.push(PromptSegment::Literal(part));
    }
    segs.push(PromptSegment::Control(SPARK_EOS));
    segs.push(PromptSegment::Control(SPARK_BOS));
    segs.push(PromptSegment::Control("<|Bot|>"));
    segs.push(PromptSegment::Control("</think>"));
    segs
}

impl SparkCudaBackend {
    pub fn new(cfg: SparkCudaConfig) -> Self {
        Self {
            cfg: Arc::new(cfg),
            inner: Arc::new(Mutex::new(SparkCudaState {
                engine: None,
                loaded_paths: HashMap::new(),
                last_used: Instant::now(),
            })),
        }
    }

    fn ensure_loaded<'a>(
        state: &'a mut SparkCudaState,
        cfg: &SparkCudaConfig,
    ) -> Result<&'a mut SparkEngine, EngineError> {
        if state.engine.is_none() {
            let eng = SparkEngine::load(
                &cfg.model_path,
                &cfg.draft_model_path,
                &cfg.tokenizer_path,
                cfg.context_size,
            )
            .map_err(EngineError::Upstream)?;
            state.engine = Some(eng);
            state.loaded_paths.clear();
        }
        state.last_used = Instant::now();
        state
            .engine
            .as_mut()
            .ok_or_else(|| EngineError::Upstream("spark-cuda failed to initialize".into()))
    }

    pub async fn stop_if_idle(&self, idle_unload: Duration) -> Result<bool, EngineError> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            if st.engine.is_some() && st.last_used.elapsed() >= idle_unload {
                st.engine = None;
                st.loaded_paths.clear();
                return Ok(true);
            }
            Ok(false)
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }

    pub async fn apply_adapter_stack(
        &self,
        stack: &[AdapterManifest],
    ) -> Result<(), EngineError> {
        let inner = self.inner.clone();
        let cfg = self.cfg.clone();
        let manifests = stack.to_vec();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            if manifests.is_empty() {
                if let Some(eng) = st.engine.as_mut() {
                    eng.set_loras(&[]).map_err(EngineError::Adapter)?;
                }
                return Ok(());
            }
            let _ = Self::ensure_loaded(&mut st, &cfg)?;
            let mut pairs = Vec::with_capacity(manifests.len());
            let mut to_load = Vec::new();
            for m in &manifests {
                let scale = m
                    .scale
                    .parse::<f32>()
                    .ok()
                    .filter(|v| v.is_finite() && *v >= 0.0)
                    .unwrap_or(1.0);
                let name = format!("{}@{}", m.slot, m.version);
                let needs_load = st.loaded_paths.get(&name).map(String::as_str) != Some(m.path.as_str());
                if needs_load {
                    to_load.push((name.clone(), m.path.clone()));
                }
                pairs.push((name, scale));
            }
            let SparkCudaState {
                engine,
                loaded_paths,
                last_used,
            } = &mut *st;
            let eng = engine
                .as_mut()
                .ok_or_else(|| EngineError::Upstream("spark-cuda unavailable".into()))?;
            for (name, path) in to_load {
                eng.load_lora(&name, &path).map_err(EngineError::Adapter)?;
                loaded_paths.insert(name, path);
            }
            eng.set_loras(&pairs).map_err(EngineError::Adapter)?;
            *last_used = Instant::now();
            Ok(())
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }
}

impl EdgeCoProcessorBackend for SparkCudaBackend {
    fn model_name(&self) -> &str {
        &self.cfg.model_name
    }

    fn upstream_url(&self) -> &str {
        "inproc://spark-cuda"
    }

    fn dspark_enabled(&self) -> bool {
        true
    }

    fn temperature_scale(&self) -> f32 {
        self.cfg.temperature_scale
    }

    fn is_managed(&self) -> bool {
        true
    }

    async fn upstream_running(&self) -> bool {
        self.inner
            .lock()
            .map(|st| st.engine.is_some())
            .unwrap_or(false)
    }

    async fn upstream_pid(&self) -> Option<u32> {
        let running = self.upstream_running().await;
        if running {
            Some(std::process::id())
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
        let inner = self.inner.clone();
        let cfg = self.cfg.clone();
        let state_owned = state.to_string();
        let qs = questions.to_vec();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            let eng = Self::ensure_loaded(&mut st, &cfg)?;
            let mut answers = Vec::with_capacity(qs.len());
            for q in &qs {
                match q {
                    DecisionQuestion::Noul {
                        id,
                        prompt,
                        false_label,
                        true_label,
                    } => {
                        let f_tok = false_label.as_deref().unwrap_or("No");
                        let t_tok = true_label.as_deref().unwrap_or("Yes");
                        let (probs_f64, sel, conf) = eng
                            .decide_noul(
                                &state_owned,
                                prompt,
                                f_tok,
                                t_tok,
                                f64::from(cfg.temperature_scale),
                                cfg.debias_noul,
                            )
                            .map_err(EngineError::Upstream)?;
                        let probs: Vec<f32> = probs_f64.into_iter().map(|v| v as f32).collect();
                        answers.push(DecisionAnswer {
                            id: id.clone(),
                            expected_score: probs.get(1).copied(),
                            confidence: conf as f32,
                            probs,
                            selected: Some(sel),
                        });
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
                        let opts_text = options
                            .iter()
                            .enumerate()
                            .map(|(i, o)| format!("{}) {}", labels[i], o))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let joined = labels.join(", ");
                        let sys = format!("Classifier. Output exactly one letter: {joined}.");
                        let tail = format!("\nAnswer with {joined} only.");
                        let segs = build_spark_segments(
                            &sys,
                            &[&state_owned, "\n", prompt, "\n", &opts_text, &tail],
                        );
                        let cands: Vec<String> = labels.iter().map(|s| (*s).to_string()).collect();
                        let (logits, _, _, _) = eng
                            .decide_candidates_segments(&segs, &cands, f64::from(cfg.temperature_scale))
                            .map_err(EngineError::Upstream)?;
                        let probs = softmax_scaled(&logits, cfg.temperature_scale);
                        let sel = argmax(&probs)?;
                        answers.push(DecisionAnswer {
                            id: id.clone(),
                            confidence: probs[sel],
                            probs,
                            selected: Some(sel),
                            expected_score: None,
                        });
                    }
                    DecisionQuestion::Score { id, prompt, levels } => {
                        if levels.is_empty() || levels.len() > OPTION_LETTERS.len() {
                            return Err(EngineError::InvalidRequest(format!(
                                "score '{id}' levels must be 1..{}",
                                OPTION_LETTERS.len()
                            )));
                        }
                        let labels = &OPTION_LETTERS[..levels.len()];
                        let lvls_text = levels
                            .iter()
                            .enumerate()
                            .map(|(i, o)| format!("{}) {}", labels[i], o))
                            .collect::<Vec<_>>()
                            .join("\n");
                        let joined = labels.join(", ");
                        let sys = format!("Scorer. Output exactly one letter: {joined}.");
                        let tail = format!("\nAnswer with {joined} only.");
                        let segs = build_spark_segments(
                            &sys,
                            &[&state_owned, "\n", prompt, "\n", &lvls_text, &tail],
                        );
                        let cands: Vec<String> = labels.iter().map(|s| (*s).to_string()).collect();
                        let (logits, _, _, _) = eng
                            .decide_candidates_segments(&segs, &cands, f64::from(cfg.temperature_scale))
                            .map_err(EngineError::Upstream)?;
                        let probs = softmax_scaled(&logits, cfg.temperature_scale);
                        let sel = argmax(&probs)?;
                        let expected: f32 = probs
                            .iter()
                            .enumerate()
                            .map(|(i, p)| *p * (i as f32))
                            .sum();
                        answers.push(DecisionAnswer {
                            id: id.clone(),
                            confidence: probs[sel],
                            probs,
                            selected: Some(sel),
                            expected_score: Some(expected),
                        });
                    }
                }
            }
            st.last_used = Instant::now();
            Ok(answers)
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }

    async fn edit_short(
        &self,
        _slot: &TaskSlot,
        req: &ShortEditRequest,
    ) -> Result<ShortEditResponse, EngineError> {
        let effective_schema =
            constrain_source_refs_schema(&req.schema, req.allowed_source_refs.as_deref());
        let gbnf = json_schema_to_gbnf(&effective_schema);
        let req_owned = req.clone();
        let inner = self.inner.clone();
        let cfg = self.cfg.clone();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            let eng = Self::ensure_loaded(&mut st, &cfg)?;
            let segs = build_spark_segments(
                &req_owned.system,
                &[&req_owned.state, "\n", &req_owned.prompt],
            );
            let opts = GenerateOptions {
                max_tokens: req_owned.max_tokens.unwrap_or(256).min(1024) as usize,
                temperature: req_owned.temperature.unwrap_or(0.0),
                grammar: Some(gbnf),
                grammar_root: Some("root".into()),
                ..GenerateOptions::default()
            };
            let generated = eng
                .generate_segments(&segs, &opts)
                .map_err(EngineError::Upstream)?;
            st.last_used = Instant::now();
            let value: Value = serde_json::from_str(&generated.text)?;
            let (verified_source_refs, rejected_source_refs) =
                verify_value_grounding(&value, req_owned.allowed_source_refs.as_deref())?;
            Ok(ShortEditResponse {
                content: generated.text,
                value,
                verified_source_refs,
                rejected_source_refs,
            })
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }

    async fn reset_lora_adapters(&self) -> Result<(), EngineError> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            if let Some(eng) = st.engine.as_mut() {
                eng.set_loras(&[]).map_err(EngineError::Adapter)?;
            }
            Ok(())
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }

    async fn apply_lora_adapter(&self, id: usize, _scale: f32) -> Result<(), EngineError> {
        Err(EngineError::Adapter(format!(
            "spark-cuda backend applies adapters by manifest path via apply_adapter_stack, not numeric llama.cpp id {id}"
        )))
    }

    async fn unload(&self) -> Result<(), EngineError> {
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || {
            let mut st = inner
                .lock()
                .map_err(|_| EngineError::Upstream("spark-cuda lock poisoned".into()))?;
            st.engine = None;
            st.loaded_paths.clear();
            Ok(())
        })
        .await
        .map_err(|e| EngineError::Upstream(format!("spark-cuda task failed: {e}")))?
    }
}
