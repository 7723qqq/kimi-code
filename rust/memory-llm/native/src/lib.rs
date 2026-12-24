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
    gpu::Gpu,
    npu::{Npu, NpuResult},
};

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
        context_size: Option<u32>,
    },
    GpuStop,
    GpuLogits {
        prompt: String,
    },
}

#[napi]
pub struct EdgeRuntime {
    npu: Arc<Mutex<Option<Npu>>>,
    gpu: Arc<Mutex<Option<Gpu>>>,
}

#[napi]
impl EdgeRuntime {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            npu: Arc::default(),
            gpu: Arc::default(),
        }
    }

    #[napi]
    pub fn request(&self, body: String) -> AsyncTask<EdgeRequest> {
        AsyncTask::new(EdgeRequest {
            npu: self.npu.clone(),
            gpu: self.gpu.clone(),
            body,
        })
    }
}

pub struct EdgeRequest {
    npu: Arc<Mutex<Option<Npu>>>,
    gpu: Arc<Mutex<Option<Gpu>>>,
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
        let mut npu = self
            .npu
            .lock()
            .map_err(|_| "The Edge runtime lock was poisoned")?;
        let response = match request {
            Request::Start {
                runtime,
                models,
                cache,
            } => {
                if npu.is_none() {
                    *npu = Some(Npu::load(
                        Path::new(&runtime),
                        Path::new(&models),
                        Path::new(&cache),
                    )?);
                }
                status(
                    npu.as_ref(),
                    self.gpu
                        .lock()
                        .map_err(|_| "The Edge GPU runtime lock was poisoned")?
                        .as_ref(),
                )
            }
            Request::Stop => {
                *npu = None;
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                *gpu = None;
                status(None, None)
            }
            Request::Status => {
                let gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                status(npu.as_ref(), gpu.as_ref())
            }
            Request::Embed { texts } => json!(
                npu.as_mut()
                    .ok_or("NPU runtime is stopped")?
                    .embeddings(&texts)?
            ),
            Request::Rerank { query, documents } => json!(
                npu.as_mut()
                    .ok_or("NPU runtime is stopped")?
                    .rerank(&query, &documents)?
            ),
            Request::Risk { text } => {
                json!(npu.as_mut().ok_or("NPU runtime is stopped")?.risk(&text)?)
            }
            Request::GpuStart {
                runtime,
                model,
                context_size,
            } => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                if gpu.is_none() {
                    *gpu = Some(Gpu::load(
                        Path::new(&runtime),
                        Path::new(&model),
                        context_size.unwrap_or(4096),
                    )?);
                }
                json!({ "pid": std::process::id(), "gpu": { "running": true, "calls": gpu.as_ref().map(|runtime| runtime.calls) } })
            }
            Request::GpuStop => {
                let mut gpu = self
                    .gpu
                    .lock()
                    .map_err(|_| "The Edge GPU runtime lock was poisoned")?;
                *gpu = None;
                json!({ "pid": std::process::id(), "gpu": { "running": false } })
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
        "gpu": gpu.map(|gpu| json!({ "running": true, "calls": gpu.calls })),
    })
}
