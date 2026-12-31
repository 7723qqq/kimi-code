mod gpu;
mod npu;
mod vision;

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
use spark_cuda::engine::{GenerateOptions, PromptSegment, SparkEngine};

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
#[serde(tag = "kind", rename_all = "camelCase")]
enum PromptSegmentInput {
    Control { text: String },
    Literal { text: String },
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    Start {
        runtime: String,
        models: String,
        cache: String,
        risk_model: Option<String>,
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
    VisionOcr {
        image_base64: Option<String>,
        image_url: Option<String>,
    },
    GpuStart {
        runtime: String,
        model: String,
        draft_model: Option<String>,
        context_size: Option<u32>,
    },
    GpuStop,
    GpuStopIfIdle {
        idle_ms: u64,
    },
    GpuLoadLora {
        name: String,
        path: String,
    },
    GpuSetLoras {
        adapters: Vec<LoraSpec>,
    },
    GpuLogits {
        prompt: String,
        loras: Option<Vec<LoraSpec>>,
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
        merge_lora: Option<String>,
        merge_lora_scale: Option<f32>,
        imp_path: Option<String>,
    },
    SparkStop,
    SparkClearCache,
    SparkLoadLora {
        name: String,
        path: String,
    },
    SparkLoadPointerHead {
        name: String,
        path: String,
    },
    SparkSetLoras {
        adapters: Vec<LoraSpec>,
    },
    SparkSetLoraRoute {
        name: String,
        route_early_id: i32,
    },
    SparkLogits {
        prompt: String,
        loras: Option<Vec<LoraSpec>>,
    },
    SparkDecide {
        prompt: Option<String>,
        segments: Option<Vec<PromptSegmentInput>>,
        candidates: Vec<String>,
        temperature_scale: Option<f64>,
        loras: Option<Vec<LoraSpec>>,
    },
    SparkDecidePointer {
        head: String,
        state: String,
        prompt: String,
        options: Vec<String>,
        loras: Option<Vec<LoraSpec>>,
    },
    SparkDecideNoul {
        state: String,
        prompt: String,
        false_label: Option<String>,
        true_label: Option<String>,
        temperature_scale: Option<f64>,
        debias: Option<bool>,
        loras: Option<Vec<LoraSpec>>,
    },
    SparkGenerate {
        prompt: Option<String>,
        segments: Option<Vec<PromptSegmentInput>>,
        max_tokens: Option<u32>,
        temperature: Option<f32>,
        top_p: Option<f32>,
        conf_thresh: Option<f32>,
        loop_escape: Option<bool>,
        escape_temp: Option<f32>,
        escape_burst: Option<u32>,
        repeat_penalty: Option<f32>,
        grammar: Option<String>,
        grammar_root: Option<String>,
        lang_vocab: Option<String>,
        stream: Option<bool>,
        loras: Option<Vec<LoraSpec>>,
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
                risk_model,
            } => {
                let mut npu = self
                    .npu
                    .lock()
                    .map_err(|_| "The Edge runtime lock was poisoned")?;
                if npu.is_none() {
                    let risk_override = risk_model
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(Path::new);
                    *npu = Some(Npu::load(
                        Path::new(&runtime),
                        Path::new(&models),
                        Path::new(&cache),
                        risk_override,
                    )?);
                }
                let gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                status(npu.as_ref(), gpu.as_ref(), spark.as_ref())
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
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                *spark = None;
                status(None, None, None)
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
                let spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                status(npu.as_ref(), gpu.as_ref(), spark.as_ref())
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
            Request::VisionOcr {
                image_base64,
                image_url,
            } => {
                let out = vision::ocr_image(image_base64.as_deref(), image_url.as_deref())?;
                json!(out)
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
                let spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                ensure_gpu_engine_slot_free(gpu.is_some(), spark.is_some(), "gpu")?;
                drop(spark);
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
            Request::GpuStopIfIdle { idle_ms } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let stopped = if let Some(rt) = gpu.as_ref() {
                    if rt.last_used.elapsed() >= std::time::Duration::from_millis(idle_ms) {
                        *gpu = None;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                json!({
                    "pid": std::process::id(),
                    "stopped": stopped,
                    "gpu": { "running": gpu.is_some() }
                })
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
            Request::GpuLogits { prompt, loras } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let rt = gpu.as_mut().ok_or("GPU runtime is stopped")?;
                let logits = with_gpu_loras(rt, loras, |engine| engine.logits(&prompt))?;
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
                let (logits, probs, selected, confidence) =
                    with_gpu_loras(rt, loras, |engine| {
                        engine.decide_candidates(
                            &prompt,
                            &candidates,
                            temperature_scale.unwrap_or(1.0),
                        )
                    })?;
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
                let fl = false_label.as_deref().unwrap_or("No");
                let tl = true_label.as_deref().unwrap_or("Yes");
                let (probs, selected, confidence) = with_gpu_loras(rt, loras, |engine| {
                    engine.decide_noul(
                        &state,
                        &prompt,
                        fl,
                        tl,
                        temperature_scale.unwrap_or(1.0),
                        debias.unwrap_or(true),
                    )
                })?;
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
                let stream_ref = self.stream.clone();
                let mut sink = |chunk: StreamChunk| {
                    if use_stream {
                        if let Ok(mut buf) = stream_ref.lock() {
                            buf.chunks.push(chunk);
                        }
                    }
                };
                let res = with_gpu_loras(rt, loras, |engine| {
                    engine.generate_with_stream(
                        &prompt,
                        max_tokens.unwrap_or(160),
                        grammar.as_deref(),
                        grammar_root.as_deref(),
                        &mut sink,
                    )
                });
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
                merge_lora,
                merge_lora_scale,
                imp_path,
            } => {
                let gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                ensure_gpu_engine_slot_free(gpu.is_some(), spark.is_some(), "spark")?;
                drop(gpu);
                if spark.is_none() {
                    let ctx_sz = context_size.unwrap_or(32768) as usize;
                    let model_path = Path::new(&model);
                    let engine = if model_path.is_dir() {
                        let lora_buf = merge_lora
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| (std::path::PathBuf::from(s.trim()), merge_lora_scale.unwrap_or(1.0)));
                        let imp_buf = imp_path
                            .as_deref()
                            .filter(|s| !s.trim().is_empty())
                            .map(|s| std::path::PathBuf::from(s.trim()));
                        SparkEngine::load_nvfp4(
                            model_path,
                            Path::new(&draft_model),
                            Path::new(&tokenizer),
                            ctx_sz,
                            lora_buf.as_ref().map(|(p, sc)| (p.as_path(), *sc)),
                            imp_buf.as_deref(),
                        )?
                    } else {
                        SparkEngine::load(
                            model_path,
                            Path::new(&draft_model),
                            Path::new(&tokenizer),
                            ctx_sz,
                        )?
                    };
                    *spark = Some(engine);
                }
                let s = spark.as_ref().ok_or("spark-cuda failed to initialize")?;
                json!({
                    "pid": std::process::id(),
                    "spark": {
                        "running": true,
                        "maxCtx": s.max_ctx,
                        "calls": s.calls,
                        "quant": if s.tgt.nv.is_some() { "nvfp4" } else { "gguf" }
                    }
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
            Request::SparkClearCache => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                rt.clear_kv_cache()?;
                json!({ "cleared": true, "cachedTokens": rt.cached_tokens() })
            }
            Request::SparkLoadLora { name, path } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let loaded = rt.load_lora(&name, Path::new(&path))?;
                json!({ "loaded": loaded })
            }
            Request::SparkLoadPointerHead { name, path } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let loaded = rt.load_pointer_head(&name, Path::new(&path))?;
                json!({ "loadedHeads": loaded })
            }
            Request::SparkSetLoras { adapters } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let pairs: Vec<(String, f32)> = adapters
                    .into_iter()
                    .map(|a| (a.name, a.scale.unwrap_or(1.0)))
                    .collect();
                let t0 = std::time::Instant::now();
                rt.set_loras(&pairs)?;
                json!({ "active": pairs.len(), "switchMs": t0.elapsed().as_secs_f64() * 1000.0 })
            }
            Request::SparkSetLoraRoute {
                name,
                route_early_id,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                rt.set_lora_route(&name, route_early_id)?;
                json!({ "name": name, "routeEarlyId": route_early_id })
            }
            Request::SparkLogits { prompt, loras } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let logits = with_spark_loras(rt, loras, |engine| engine.logits(&prompt))?;
                json!({ "logits": logits, "calls": rt.calls })
            }
            Request::SparkDecide {
                prompt,
                segments,
                candidates,
                temperature_scale,
                loras,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let (logits, probs, selected, confidence) =
                    with_spark_loras(rt, loras, |engine| {
                        let temp = temperature_scale.unwrap_or(1.0);
                        if let Some(ref seg_inputs) = segments {
                            let seg_refs: Vec<PromptSegment<'_>> = seg_inputs
                                .iter()
                                .map(|s| match s {
                                    PromptSegmentInput::Control { text } => {
                                        PromptSegment::Control(text.as_str())
                                    }
                                    PromptSegmentInput::Literal { text } => {
                                        PromptSegment::Literal(text.as_str())
                                    }
                                })
                                .collect();
                            engine.decide_candidates_segments(&seg_refs, &candidates, temp)
                        } else {
                            let prompt_str = prompt.as_deref().ok_or_else(|| {
                                "sparkDecide requires prompt or segments".to_string()
                            })?;
                            engine.decide_candidates(prompt_str, &candidates, temp)
                        }
                    })?;
                json!({
                    "logits": logits,
                    "probs": probs,
                    "selected": selected,
                    "confidence": confidence,
                    "calls": rt.calls,
                })
            }
            Request::SparkDecidePointer {
                head,
                state,
                prompt,
                options,
                loras,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let (scores, probs, selected, confidence, temperature) =
                    with_spark_loras(rt, loras, |engine| {
                        engine.decide_pointer(&head, &state, &prompt, &options)
                    })?;
                json!({
                    "scores": scores,
                    "probs": probs,
                    "selected": selected,
                    "confidence": confidence,
                    "temperature": temperature,
                    "calls": rt.calls,
                    "prefixHits": rt.prefix_hits,
                })
            }
            Request::SparkDecideNoul {
                state,
                prompt,
                false_label,
                true_label,
                temperature_scale,
                debias,
                loras,
            } => {
                let mut spark = self
                    .spark
                    .lock()
                    .map_err(|_| "The Edge spark-cuda lock was poisoned")?;
                let rt = spark.as_mut().ok_or("spark-cuda runtime is stopped")?;
                let fl = false_label.as_deref().unwrap_or("No");
                let tl = true_label.as_deref().unwrap_or("Yes");
                let (probs, selected, confidence) = with_spark_loras(rt, loras, |engine| {
                    engine.decide_noul(
                        &state,
                        &prompt,
                        fl,
                        tl,
                        temperature_scale.unwrap_or(1.0),
                        debias.unwrap_or(true),
                    )
                })?;
                json!({
                    "probs": probs,
                    "selected": selected,
                    "confidence": confidence,
                    "calls": rt.calls,
                })
            }
            Request::SparkGenerate {
                prompt,
                segments,
                max_tokens,
                temperature,
                top_p,
                conf_thresh,
                loop_escape,
                escape_temp,
                escape_burst,
                repeat_penalty,
                grammar,
                grammar_root,
                lang_vocab,
                stream,
                loras,
            } => {
                let use_stream = stream.unwrap_or(false);
                if use_stream && let Ok(mut buf) = self.stream.lock() {
                    buf.chunks.clear();
                    buf.done = false;
                }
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
                    grammar,
                    grammar_root,
                    lang_vocab,
                };
                let stream_ref = self.stream.clone();
                let mut sink = |chunk: spark_cuda::engine::StreamChunk| {
                    if use_stream && let Ok(mut buf) = stream_ref.lock() {
                        buf.chunks.push(StreamChunk {
                            t_ms: chunk.t_ms,
                            tok: chunk.tok,
                            acc: chunk.acc,
                            text: chunk.text,
                        });
                    }
                };
                let res = with_spark_loras(rt, loras, |engine| {
                    if let Some(ref seg_inputs) = segments {
                        let seg_refs: Vec<PromptSegment<'_>> = seg_inputs
                            .iter()
                            .map(|s| match s {
                                PromptSegmentInput::Control { text } => {
                                    PromptSegment::Control(text.as_str())
                                }
                                PromptSegmentInput::Literal { text } => {
                                    PromptSegment::Literal(text.as_str())
                                }
                            })
                            .collect();
                        engine.generate_segments_with_stream(&seg_refs, &opts, &mut sink)
                    } else {
                        let prompt_str = prompt
                            .as_deref()
                            .ok_or_else(|| "sparkGenerate requires prompt or segments".to_string())?;
                        engine.generate_with_stream(prompt_str, &opts, &mut sink)
                    }
                });
                if use_stream && let Ok(mut buf) = self.stream.lock() {
                    buf.done = true;
                }
                let res = res?;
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
                    "prefixReusedTokens": res.prefix_reused_tokens,
                    "prefixCacheHit": res.prefix_cache_hit,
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

fn with_lora_override<R, T, E>(
    rt: &mut R,
    loras: Option<Vec<LoraSpec>>,
    get_active: impl FnOnce(&R) -> Vec<(String, f32)>,
    set_active: impl Fn(&mut R, &[(String, f32)]) -> std::result::Result<(), E>,
    run: impl FnOnce(&mut R) -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    let Some(specs) = loras else {
        return run(rt);
    };
    let pairs: Vec<(String, f32)> = specs
        .into_iter()
        .map(|a| (a.name, a.scale.unwrap_or(1.0)))
        .collect();
    let prev = get_active(rt);
    let changed = prev != pairs;
    if changed {
        set_active(rt, &pairs)?;
    }
    let out = run(rt);
    if changed {
        let _ = set_active(rt, &prev);
    }
    out
}

fn with_gpu_loras<T>(
    rt: &mut Gpu,
    loras: Option<Vec<LoraSpec>>,
    run: impl FnOnce(&mut Gpu) -> NpuResult<T>,
) -> NpuResult<T> {
    with_lora_override(
        rt,
        loras,
        |engine| engine.active_loras(),
        |engine, next| engine.set_loras(next),
        run,
    )
}

fn with_spark_loras<T>(
    rt: &mut SparkEngine,
    loras: Option<Vec<LoraSpec>>,
    run: impl FnOnce(&mut SparkEngine) -> std::result::Result<T, String>,
) -> std::result::Result<T, String> {
    with_lora_override(
        rt,
        loras,
        |engine| engine.active_loras(),
        |engine, next| engine.set_loras(next),
        run,
    )
}

fn ensure_gpu_engine_slot_free(
    gpu_running: bool,
    spark_running: bool,
    target: &str,
) -> NpuResult<()> {
    match target {
        "gpu" if spark_running => Err(
            "Cannot start llama.cpp GPU runtime while spark-cuda is running; call sparkStop first"
                .into(),
        ),
        "spark" if gpu_running => Err(
            "Cannot start spark-cuda runtime while llama.cpp GPU runtime is running; call gpuStop first"
                .into(),
        ),
        _ => Ok(()),
    }
}

fn status(npu: Option<&Npu>, gpu: Option<&Gpu>, spark: Option<&SparkEngine>) -> Value {
    json!({
        "pid": std::process::id(),
        "npu": npu.map(|npu| json!({
            "embed": { "devices": npu.embed.devices, "calls": npu.embed.calls },
            "rerank": { "devices": npu.rerank.devices, "calls": npu.rerank.calls },
            "risk": { "devices": npu.risk.devices, "calls": npu.risk.calls },
        })),
        "gpu": gpu.map(|gpu| json!({
            "running": true,
            "dspark": gpu.has_draft(),
            "calls": gpu.calls,
            "model": gpu.model_path,
            "loadedLoras": gpu.loaded_loras(),
            "activeLoras": gpu.active_loras().into_iter().map(|(name, scale)| json!({ "name": name, "scale": scale })).collect::<Vec<_>>(),
        })),
        "spark": spark.map(|s| json!({
            "running": true,
            "maxCtx": s.max_ctx,
            "calls": s.calls,
            "loadedLoras": s.loaded_loras(),
            "activeLoras": s.active_loras().into_iter().map(|(name, scale)| json!({ "name": name, "scale": scale })).collect::<Vec<_>>(),
            "cachedTokens": s.cached_tokens(),
            "prefixHits": s.prefix_hits,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::{LoraSpec, ensure_gpu_engine_slot_free, with_lora_override};

    #[test]
    fn gpu_and_spark_slots_are_mutually_exclusive() {
        assert!(ensure_gpu_engine_slot_free(false, false, "gpu").is_ok());
        assert!(ensure_gpu_engine_slot_free(true, false, "gpu").is_ok());
        assert!(ensure_gpu_engine_slot_free(false, true, "spark").is_ok());
        assert!(
            ensure_gpu_engine_slot_free(false, true, "gpu")
                .unwrap_err()
                .to_string()
                .contains("sparkStop")
        );
        assert!(
            ensure_gpu_engine_slot_free(true, false, "spark")
                .unwrap_err()
                .to_string()
                .contains("gpuStop")
        );
    }

    #[test]
    fn scoped_lora_override_restores_previous_state_on_ok_and_err() {
        let mut active = vec![("base_sticky".to_string(), 0.5_f32)];
        let seen = with_lora_override(
            &mut active,
            Some(vec![LoraSpec {
                name: "prompt_opt".to_string(),
                scale: Some(1.0),
            }]),
            |state| state.clone(),
            |state, next| {
                *state = next.to_vec();
                Ok::<(), &str>(())
            },
            |state| Ok(state.clone()),
        )
        .unwrap();
        assert_eq!(seen, vec![("prompt_opt".to_string(), 1.0)]);
        assert_eq!(active, vec![("base_sticky".to_string(), 0.5)]);

        let err = with_lora_override::<_, (), &str>(
            &mut active,
            Some(vec![]),
            |state| state.clone(),
            |state, next| {
                *state = next.to_vec();
                Ok(())
            },
            |_| Err("boom"),
        );
        assert_eq!(err, Err("boom"));
        assert_eq!(active, vec![("base_sticky".to_string(), 0.5)]);
    }
}
