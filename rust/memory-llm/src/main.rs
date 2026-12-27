use memory_llm::adapter::registry::AdapterRegistry;
use memory_llm::backend::process::{ManagedLlamaProcess, ManagedProcessConfig};
use memory_llm::backend::{
    EdgeBackend, EdgeCoProcessorBackend, LlamaServerBackend, LlamaServerConfig, SparkCudaBackend,
    SparkCudaConfig,
};
use memory_llm::scheduler::{Scheduler, DEFAULT_QUEUE_CAPACITY};
use memory_llm::server::{build_router, AppState};
use memory_llm::types::SidecarState;
use memory_llm::vision::{VisionCache, DEFAULT_VISION_CACHE_MAX_BYTES};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::{info, warn};

fn sha256_file_hex(path: &std::path::Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0_u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hex::encode(hasher.finalize()))
}

fn is_loopback_host(host: &str) -> bool {
    let trimmed = host.trim().trim_start_matches('[').trim_end_matches(']');
    trimmed == "127.0.0.1"
        || trimmed == "::1"
        || trimmed.eq_ignore_ascii_case("localhost")
        || trimmed.starts_with("127.")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "memory_llm=info".into()),
        )
        .init();

    let host = std::env::var("MEMORY_LLM_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    if !is_loopback_host(&host) {
        return Err(format!("refusing to bind non-loopback host: {host}").into());
    }
    let port: u16 = std::env::var("MEMORY_LLM_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8090);
    let upstream_host =
        std::env::var("MEMORY_LLM_UPSTREAM_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let upstream_port: u16 = std::env::var("MEMORY_LLM_UPSTREAM_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    let upstream_url = std::env::var("MEMORY_LLM_UPSTREAM_URL")
        .unwrap_or_else(|_| format!("http://{upstream_host}:{upstream_port}"));
    let model_name =
        std::env::var("MEMORY_LLM_MODEL").unwrap_or_else(|_| "spark-x2.6-4b".into());
    let dspark_enabled = std::env::var("MEMORY_LLM_DSPARK")
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(true);
    let decide_timeout_ms: u64 = std::env::var("MEMORY_LLM_DECIDE_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_500);
    let edit_timeout_ms: u64 = std::env::var("MEMORY_LLM_EDIT_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5_000);
    let temperature_scale: f32 = std::env::var("MEMORY_LLM_TEMP_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &f32| *v > 0.0 && v.is_finite())
        .unwrap_or(1.0);
    let base_sha = std::env::var("MEMORY_LLM_BASE_SHA256")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("MEMORY_LLM_MODEL_PATH")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .and_then(|p| sha256_file_hex(std::path::Path::new(&p)))
        })
        .unwrap_or_else(|| "unknown-base-sha256".into());
    let tok_sha = std::env::var("MEMORY_LLM_TOKENIZER_SHA256")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            std::env::var("MEMORY_LLM_TOKENIZER_PATH")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .and_then(|p| sha256_file_hex(std::path::Path::new(&p)))
        })
        .unwrap_or_else(|| "spark-x2.6-tok-131k".into());
    let dead_letter = PathBuf::from(
        std::env::var("MEMORY_LLM_DEAD_LETTER").unwrap_or_else(|_| "dead_letter.jsonl".into()),
    );
    let vision_cache_dir = PathBuf::from(
        std::env::var("MEMORY_LLM_VISION_CACHE_DIR")
            .unwrap_or_else(|_| ".cache/vision-digests".into()),
    );
    let vision_cache_max_bytes: u64 = std::env::var("MEMORY_LLM_VISION_CACHE_MAX_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_VISION_CACHE_MAX_BYTES);
    let idle_unload_ms: u64 = std::env::var("MEMORY_LLM_IDLE_UNLOAD_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600_000);

    let backend_kind = std::env::var("MEMORY_LLM_BACKEND")
        .unwrap_or_else(|_| "llama".into())
        .trim()
        .to_ascii_lowercase();
    let backend: EdgeBackend = if backend_kind == "spark-cuda" {
        let model_path = std::env::var("MEMORY_LLM_MODEL_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or("MEMORY_LLM_BACKEND=spark-cuda requires MEMORY_LLM_MODEL_PATH")?;
        let draft_model_path = std::env::var("MEMORY_LLM_DRAFT_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or("MEMORY_LLM_BACKEND=spark-cuda requires MEMORY_LLM_DRAFT_PATH")?;
        let tokenizer_path = std::env::var("MEMORY_LLM_TOKENIZER_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .ok_or("MEMORY_LLM_BACKEND=spark-cuda requires MEMORY_LLM_TOKENIZER_PATH")?;
        let ctx_size: usize = std::env::var("MEMORY_LLM_CTX_SIZE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(16384);
        SparkCudaBackend::new(SparkCudaConfig {
            model_path: PathBuf::from(model_path),
            draft_model_path: PathBuf::from(draft_model_path),
            tokenizer_path: PathBuf::from(tokenizer_path),
            context_size: ctx_size,
            model_name,
            temperature_scale,
            debias_noul: true,
        })
        .into()
    } else if backend_kind == "llama" {
        let managed = match (
            std::env::var("MEMORY_LLM_LLAMA_EXE").ok(),
            std::env::var("MEMORY_LLM_MODEL_PATH").ok(),
        ) {
            (Some(exe), Some(model_path)) if !exe.is_empty() && !model_path.is_empty() => {
                let draft_model_path = std::env::var("MEMORY_LLM_DRAFT_PATH")
                    .ok()
                    .filter(|s| !s.is_empty() && dspark_enabled)
                    .map(PathBuf::from);
                let lora_path = std::env::var("MEMORY_LLM_LORA_PATH")
                    .ok()
                    .filter(|s| !s.is_empty())
                    .map(PathBuf::from);
                let lora_scale: f32 = std::env::var("MEMORY_LLM_LORA_SCALE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .filter(|v: &f32| *v >= 0.0 && v.is_finite())
                    .unwrap_or(1.0);
                let ctx_size: u32 = std::env::var("MEMORY_LLM_CTX_SIZE")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(4096);
                let sleep_idle_seconds: Option<u32> = std::env::var("MEMORY_LLM_SLEEP_IDLE_SECONDS")
                    .ok()
                    .and_then(|v| v.parse().ok());
                Some(ManagedLlamaProcess::new(ManagedProcessConfig {
                    llama_exe: PathBuf::from(exe),
                    model_path: PathBuf::from(model_path),
                    draft_model_path,
                    lora_path,
                    lora_scale,
                    host: upstream_host,
                    port: upstream_port,
                    ctx_size,
                    sleep_idle_seconds,
                    startup_timeout: Duration::from_secs(90),
                })?)
            }
            _ => None,
        };
        let llama = LlamaServerBackend::new(
            LlamaServerConfig {
                upstream_url,
                model_name,
                dspark_enabled,
                decide_timeout: Duration::from_millis(decide_timeout_ms),
                edit_timeout: Duration::from_millis(edit_timeout_ms),
                temperature_scale,
                debias_noul: true,
            },
            managed,
        )?;
        llama.into()
    } else {
        return Err(format!("unsupported MEMORY_LLM_BACKEND: {backend_kind} (expected 'llama' or 'spark-cuda')").into());
    };
    let is_managed = backend.is_managed();

    if !is_managed {
        let _ = backend.reset_lora_adapters().await;
    }

    let scheduler = Scheduler::new(DEFAULT_QUEUE_CAPACITY, dead_letter);
    if is_managed {
        scheduler.set_state(SidecarState::Unloaded).await;
    }

    if is_managed && idle_unload_ms > 0 {
        let reaper_backend = backend.clone();
        let reaper_scheduler = scheduler.clone();
        let idle_dur = Duration::from_millis(idle_unload_ms);
        let tick = Duration::from_millis(idle_unload_ms.clamp(500, 5_000));
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                match reaper_backend.stop_if_idle(idle_dur).await {
                    Ok(true) => {
                        reaper_scheduler.set_state(SidecarState::Unloaded).await;
                    }
                    Ok(false) => {}
                    Err(err) => warn!("idle reaper failed: {err}"),
                }
            }
        });
    }

    let shutdown_backend = backend.clone();
    let state = AppState {
        backend,
        scheduler,
        registry: Arc::new(RwLock::new(AdapterRegistry::new(base_sha, tok_sha, 1))),
        vision_cache: Arc::new(VisionCache::new(vision_cache_dir, vision_cache_max_bytes)),
    };

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!("memory-llm sidecar listening on http://{addr} (managed={is_managed}, idleUnloadMs={idle_unload_ms})");
    axum::serve(listener, build_router(state))
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = shutdown_backend.unload().await;
        })
        .await?;
    Ok(())
}
