use crate::types::EngineError;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tracing::{info, warn};

#[derive(Debug, Clone)]
pub struct ManagedProcessConfig {
    pub llama_exe: PathBuf,
    pub model_path: PathBuf,
    pub draft_model_path: Option<PathBuf>,
    pub lora_path: Option<PathBuf>,
    pub lora_scale: f32,
    pub host: String,
    pub port: u16,
    pub ctx_size: u32,
    pub sleep_idle_seconds: Option<u32>,
    pub startup_timeout: Duration,
}

struct ManagedInner {
    child: Option<Child>,
    last_used: Instant,
}

#[derive(Clone)]
pub struct ManagedLlamaProcess {
    cfg: ManagedProcessConfig,
    health_url: String,
    client: reqwest::Client,
    inner: Arc<Mutex<ManagedInner>>,
}

impl ManagedLlamaProcess {
    pub fn new(cfg: ManagedProcessConfig) -> Result<Self, EngineError> {
        let client = reqwest::Client::builder().build()?;
        let health_url = format!("http://{}:{}/health", cfg.host, cfg.port);
        Ok(Self {
            cfg,
            health_url,
            client,
            inner: Arc::new(Mutex::new(ManagedInner {
                child: None,
                last_used: Instant::now(),
            })),
        })
    }

    pub async fn touch(&self) {
        let mut inner = self.inner.lock().await;
        inner.last_used = Instant::now();
    }

    pub async fn is_running(&self) -> bool {
        let mut inner = self.inner.lock().await;
        if let Some(child) = inner.child.as_mut() {
            match child.try_wait() {
                Ok(None) => return true,
                Ok(Some(status)) => {
                    warn!("managed llama-server exited with status {status}");
                    inner.child = None;
                }
                Err(err) => {
                    warn!("failed to poll managed llama-server: {err}");
                    inner.child = None;
                }
            }
        }
        false
    }

    pub async fn ensure_started(&self) -> Result<(), EngineError> {
        let mut inner = self.inner.lock().await;
        if let Some(child) = inner.child.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                inner.last_used = Instant::now();
                return Ok(());
            }
            warn!("managed llama-server crashed; respawning");
            inner.child = None;
        }

        let mut cmd = Command::new(&self.cfg.llama_exe);
        cmd.arg("-m")
            .arg(&self.cfg.model_path)
            .arg("--host")
            .arg(&self.cfg.host)
            .arg("--port")
            .arg(self.cfg.port.to_string())
            .arg("-c")
            .arg(self.cfg.ctx_size.to_string())
            .arg("-ngl")
            .arg("99")
            .arg("-fa")
            .arg("on")
            .arg("-np")
            .arg("1")
            .arg("--jinja");

        if let Some(draft) = &self.cfg.draft_model_path {
            cmd.arg("-md")
                .arg(draft)
                .arg("--spec-type")
                .arg("draft-dspark")
                .arg("--spec-draft-sampling")
                .arg("greedy")
                .arg("--spec-draft-n-max")
                .arg("7")
                .arg("--spec-draft-p-min")
                .arg("0")
                .arg("-ngld")
                .arg("99")
                .arg("-ctk")
                .arg("f16")
                .arg("-ctv")
                .arg("f16")
                .arg("-ctkd")
                .arg("f16")
                .arg("-ctvd")
                .arg("f16");
        }
        if let Some(secs) = self.cfg.sleep_idle_seconds {
            cmd.arg("--sleep-idle-seconds").arg(secs.to_string());
        }
        if let Some(lora) = &self.cfg.lora_path {
            cmd.arg("--lora").arg(lora);
        }

        cmd.kill_on_drop(true)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());

        let mut child = cmd
            .spawn()
            .map_err(|e| EngineError::Upstream(format!("failed to spawn llama-server: {e}")))?;

        let deadline = Instant::now() + self.cfg.startup_timeout;
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(EngineError::Upstream(format!(
                    "llama-server exited during startup with {status}"
                )));
            }
            if let Ok(resp) = self
                .client
                .get(&self.health_url)
                .timeout(Duration::from_secs(2))
                .send()
                .await
            {
                if resp.status().is_success() {
                    if self.cfg.lora_path.is_some() {
                        let lora_url =
                            format!("http://{}:{}/lora-adapters", self.cfg.host, self.cfg.port);
                        let _ = self
                            .client
                            .post(&lora_url)
                            .timeout(Duration::from_secs(5))
                            .json(&serde_json::json!([{ "id": 0, "scale": self.cfg.lora_scale }]))
                            .send()
                            .await;
                    }
                    info!(
                        "managed llama-server ready at {} (dspark={})",
                        self.health_url,
                        self.cfg.draft_model_path.is_some()
                    );
                    inner.child = Some(child);
                    inner.last_used = Instant::now();
                    return Ok(());
                }
            }
            if Instant::now() >= deadline {
                let _ = child.kill().await;
                let _ = child.wait().await;
                return Err(EngineError::Upstream("llama-server startup timeout".into()));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    pub async fn stop(&self) -> Result<bool, EngineError> {
        let mut inner = self.inner.lock().await;
        if let Some(mut child) = inner.child.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
            info!("managed llama-server stopped and VRAM released");
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn stop_if_idle(&self, idle_unload: Duration) -> Result<bool, EngineError> {
        let should_stop = {
            let mut inner = self.inner.lock().await;
            if let Some(child) = inner.child.as_mut() {
                if matches!(child.try_wait(), Ok(None)) {
                    inner.last_used.elapsed() >= idle_unload
                } else {
                    inner.child = None;
                    false
                }
            } else {
                false
            }
        };
        if should_stop {
            self.stop().await
        } else {
            Ok(false)
        }
    }

    pub async fn pid(&self) -> Option<u32> {
        let inner = self.inner.lock().await;
        inner.child.as_ref().and_then(|c| c.id())
    }
}
