mod gpu;
mod npu;

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use napi::{Env, Result, Task, bindgen_prelude::AsyncTask};
use napi_derive::napi;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    gpu::{Gpu, StreamChunk},
    npu::{Npu, NpuResult},
};
use spark_cuda::engine::{GenerateOptions, SparkEngine};

#[derive(Default)]
struct StreamBuffer {
    chunks: Vec<StreamChunk>,
    done: bool,
}

#[derive(Deserialize)]
struct LoraSpec {
    name: String,
    scale: Option<f32>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    Start {
        runtime: String,
        models: String,
        cache: String,
    },
    Status,
    Stop,
    Embed {
        texts: Vec<String>,
    },
    Rerank {
        query: String,
        documents: Vec<String>,
    },
    Risk {
        text: String,
    },
    GpuStart {
        runtime: String,
        model: String,
        draft_model: Option<String>,
        context_size: Option<u32>,
    },
    GpuStop,
    GpuLoadLora {
        name: String,
        path: String,
    },
    GpuSetLoras {
        adapters: Vec<LoraSpec>,
    },
    GpuLogits {
        prompt: String,
    },
    GpuDecide {
        prompt: String,
        candidates: Vec<String>,
        temperature_scale: Option<f64>,
        loras: Option<Vec<LoraSpec>>,
    },
    GpuDecideNoul {
        state: String,
        prompt: String,
        false_label: Option<String>,
        true_label: Option<String>,
        temperature_scale: Option<f64>,
        debias: Option<bool>,
        loras: Option<Vec<LoraSpec>>,
    },
    GpuGenerate {
        prompt: String,
        max_tokens: Option<u32>,
        grammar: Option<String>,
        grammar_root: Option<String>,
        stream: Option<bool>,
        loras: Option<Vec<LoraSpec>>,
    },
    SparkStart {
        model: String,
        draft_model: String,
        tokenizer: String,
        context_size: Option<u32>,
    },
    SparkStop,
    SparkGenerate {
        prompt: String,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        top_p: Option<f32>,
        conf_thresh: Option<f32>,
        loop_escape: Option<bool>,
        escape_temp: Option<f32>,
        escape_burst: Option<u32>,
        repeat_penalty: Option<f32>,
    },
    StreamPoll,
}

#[napi]
pub struct EdgeRuntime {
    npu: Arc<Mutex<Option<Npu>>>,
    gpu: Arc<Mutex<Option<Gpu>>>,
    spark: Arc<Mutex<Option<SparkEngine>>>,
    stream: Arc<Mutex<StreamBuffer>>,
}

#[napi]
impl EdgeRuntime {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            npu: Arc::default(),
            gpu: Arc::default(),
            spark: Arc::default(),
            stream: Arc::default(),
        }
    }

    #[napi]
    pub fn request(&self, body: String) -> AsyncTask<EdgeRequest> {
        AsyncTask::new(EdgeRequest {
            npu: self.npu.clone(),
            gpu: self.gpu.clone(),
            spark: self.spark.clone(),
            stream: self.stream.clone(),
            body,
        })
    }
}

pub struct EdgeRequest {
    npu: Arc<Mutex<Option<Npu>>>,
    gpu: Arc<Mutex<Option<Gpu>>>,
    spark: Arc<Mutex<Option<SparkEngine>>>,
    stream: Arc<Mutex<StreamBuffer>>,
    body: String,
}

impl Task for EdgeRequest {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> Result<String> {
        self.execute()
            .map_err(|err| napi::Error::from_reason(err.to_string()))
    }

    fn resolve(&mut self, _: Env, result: String) -> Result<String> {
        Ok(result)
    }
}

impl EdgeRequest {
    fn execute(&self) -> NpuResult<String> {
        let request = serde_json::from_str::<Request>(&self.body)?;
        let response = match request {
            Request::Start {
                runtime,
                models,
                cache,
            } => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                if npu.is_none() {
                    *npu = Some(Npu::load(
                        Path::new(&runtime),
                        Path::new(&models),
                        Path::new(&cache),
                    )?);
                }
                let gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                status(npu.as_ref(), gpu.as_ref())
            }
            Request::Stop => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                *npu = None;
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                *gpu = None;
                status(None, None)
            }
            Request::Status => {
                let npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                let gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                status(npu.as_ref(), gpu.as_ref())
            }
            Request::Embed { texts } => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                json!(
                    npu.as_mut()
                        .ok_or("NPU runtime is stopped")?
                        .embeddings(&texts)?
                )
            }
            Request::Rerank { query, documents } => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                json!(
                    npu.as_mut()
                        .ok_or("NPU runtime is stopped")?
                        .rerank(&query, &documents)?
                )
            }
            Request::Risk { text } => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                json!(npu.as_mut().ok_or("NPU runtime is stopped")?.risk(&text)?)
            }
            Request::GpuStart {
                runtime,
                model,
                draft_model,
                context_size,
            } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                if gpu.is_none() {
                    let dp = draft_model.as_deref().map(Path::new);
                    *gpu = Some(Gpu::load(
                        Path::new(&runtime),
                        Path::new(&model),
                        dp,
                        context_size.unwrap_or(4096),
                    )?);
                }
                json!({ "pid": std::process::id(), "gpu": { "running": true, "dspark": gpu.as_ref().map(|runtime| runtime.has_draft()), "calls": gpu.as_ref().map(|runtime| runtime.calls) } })
            }
            Request::GpuStop => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                *gpu = None;
                json!({ "pid": std::process::id(), "gpu": { "running": false } })
            }
            Request::GpuLoadLora { name, path } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                rt.load_lora(&name, Path::new(&path))?;
                json!({ "loaded": rt.loaded_loras() })
            }
            Request::GpuSetLoras { adapters } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                let pairs: Vec<(String, f32)> = adapters
                    .into_iter()
                    .map(|a| (a.name, a.scale.unwrap_or(1.0)))
                    .collect();
                let t0 = std::time::Instant::now();
                rt.set_loras(&pairs)?;
                json!({ "active": pairs.len(), "switchMs": t0.elapsed().as_secs_f64() * 1000.0 })
            }
            Request::GpuLogits { prompt } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let logits = gpu
                    .as_mut()
                    .ok_or("GPU runtime is stopped")?
                    .logits(&prompt)?;
                json!({ "logits": logits, "calls": gpu.as_ref().map(|runtime| runtime.calls) })
            }
            Request::GpuDecide {
                prompt,
                candidates,
                temperature_scale,
                loras,
            } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                if let Some(specs) = loras {
                    let pairs: Vec<(String, f32)> = specs
                        .into_iter()
                        .map(|a| (a.name, a.scale.unwrap_or(1.0)))
                        .collect();
                    rt.set_loras(&pairs)?;
                }
                let (logits, probs, selected, confidence) =
                    rt.decide_candidates(&prompt, &candidates, temperature_scale.unwrap_or(1.0))?;
                json!({
                    "logits": logits,
                    "probs": probs,
                    "selected": selected,
                    "confidence": confidence,
                    "calls": gpu.as_ref().map(|runtime| runtime.calls),
                })
            }
            Request::GpuDecideNoul {
                state,
                prompt,
                false_label,
                true_label,
                temperature_scale,
                debias,
                loras,
            } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                if let Some(specs) = loras {
                    let pairs: Vec<(String, f32)> = specs
                        .into_iter()
                        .map(|a| (a.name, a.scale.unwrap_or(1.0)))
                        .collect();
                    rt.set_loras(&pairs)?;
                }
                let fl = false_label.as_deref().unwrap_or("No");
                let tl = true_label.as_deref().unwrap_or("Yes");
                let (probs, selected, confidence) = rt.decide_noul(
                        &state,
                        &prompt,
                        fl,
                        tl,
                        temperature_scale.unwrap_or(1.0),
                        debias.unwrap_or(true),
                    )?;
                json!({
                    "probs": probs,
                    "selected": selected,
                    "confidence": confidence,
                    "calls": gpu.as_ref().map(|runtime| runtime.calls),
                })
            }
            Request::GpuGenerate {
                prompt,
                max_tokens,
                grammar,
                grammar_root,
                stream,
                loras,
            } => {
                let t0 = std::time::Instant::now();
                let use_stream = stream.unwrap_or(false);
                if use_stream {
                    if let Ok(mut buf) = self.stream.lock() {
                        buf.chunks.clear();
                        buf.done = false;
                    }
                }
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                if let Some(specs) = loras {
                    let pairs: Vec<(String, f32)> = specs
                        .into_iter()
                        .map(|a| (a.name, a.scale.unwrap_or(1.0)))
                        .collect();
                    rt.set_loras(&pairs)?;
                }
                let stream_ref = self.stream.clone();
                let mut sink = |chunk: StreamChunk| {
                    if use_stream {
                        if let Ok(mut buf) = stream_ref.lock() {
                            buf.chunks.push(chunk);
                        }
                    }
                };
                let res = rt.generate_with_stream(
                        &prompt,
                        max_tokens.unwrap_or(160),
                        grammar.as_deref(),
                        grammar_root.as_deref(),
                        &mut sink,
                    );
                if use_stream {
                    if let Ok(mut buf) = self.stream.lock() {
                        buf.done = true;
                    }
                }
                let (text, tokens) = res?;
                json!({
                    "text": text,
                    "tokens": tokens,
                    "elapsedMs": t0.elapsed().as_secs_f64() * 1000.0,
                    "calls": gpu.as_ref().map(|runtime| runtime.calls),
                })
            }
            Request::SparkStart {
                model,
                draft_model,
                tokenizer,
                context_size,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                if spark.is_none() {
                    let ctx_sz = context_size.unwrap_or(32768) as usize;
                    *spark = Some(SparkEngine::load(
                        Path::new(&model),
                        Path::new(&draft_model),
                        Path::new(&tokenizer),
                        ctx_sz,
                    )?);
                }
                let s = spark.as_ref().ok_or("spark-cuda failed to initialize")?;
                json!({
                    "pid": std::process::id(),
                    "spark": { "running": true, "maxCtx": s.max_ctx, "calls": s.calls }
                })
            }
            Request::SparkStop => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                *spark = None;
                json!({ "pid": std::process::id(), "spark": { "running": false } })
            }
            Request::SparkGenerate {
                prompt,
                max_tokens,
                temperature,
                top_p,
                conf_thresh,
                loop_escape,
                escape_temp,
                escape_burst,
                repeat_penalty,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let defaults = GenerateOptions::default();
                let opts = GenerateOptions {
                    max_tokens: max_tokens.unwrap_or(defaults.max_tokens as u32) as usize,
                    temperature: temperature.unwrap_or(defaults.temperature),
                    top_p: top_p.unwrap_or(defaults.top_p),
                    conf_thresh: conf_thresh.unwrap_or(defaults.conf_thresh),
                    loop_escape: loop_escape.unwrap_or(defaults.loop_escape),
                    escape_temp: escape_temp.unwrap_or(defaults.escape_temp),
                    escape_burst: escape_burst.unwrap_or(defaults.escape_burst as u32) as usize,
                    repeat_penalty: repeat_penalty.unwrap_or(defaults.repeat_penalty),
                    stop_strings: defaults.stop_strings,
                };
                let res = rt.generate(&prompt, &opts)?;
                json!({
                    "text": res.text,
                    "tokens": res.tokens,
                    "wallMs": res.wall_ms,
                    "tps": res.tps,
                    "stopReason": res.stop_reason,
                    "steps": res.steps,
                    "drafted": res.drafted,
                    "accepted": res.accepted,
                    "m4Steps": res.m4_steps,
                    "loopEscapes": res.loop_escapes,
                    "draftMs": res.draft_ms,
                    "verifyMs": res.verify_ms,
                    "injectMs": res.inject_ms,
                    "prefillMs": res.prefill_ms,
                    "calls": rt.calls,
                })
            }
            Request::StreamPoll => {
                let mut buf = self
                    .stream
                    .lock()
                    .map_err(|_| "The Edge stream buffer lock was poisoned")?;
                let chunks = std::mem::take(&mut buf.chunks);
                let done = buf.done;
                json!({ "chunks": chunks, "done": done })
            }
        };
        Ok(serde_json::to_string(&response)?)
    }
}

fn status(npu: Option<&Npu>, gpu: Option<&Gpu>) -> Value {
    json!({
        "pid": std::process::id(),
        "npu": npu.map(|npu| json!({
            "embed": { "devices": npu.embed.devices, "calls": npu.embed.calls },
            "rerank": { "devices": npu.rerank.devices, "calls": npu.rerank.calls },
            "risk": { "devices": npu.risk.devices, "calls": npu.risk.calls },
        })),
        "gpu": gpu.map(|gpu| json!({ "running": true, "dspark": gpu.has_draft(), "calls": gpu.calls, "model": gpu.model_path })),
    })
}
