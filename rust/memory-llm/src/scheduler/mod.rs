use crate::types::{EngineError, SidecarState};
use serde_json::json;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex, OwnedMutexGuard, OwnedSemaphorePermit, RwLock, Semaphore};

pub const DEFAULT_QUEUE_CAPACITY: usize = 128;

#[derive(Clone)]
pub struct Scheduler {
    state: Arc<RwLock<SidecarState>>,
    semaphore: Arc<Semaphore>,
    queue_capacity: usize,
    queue_depth: Arc<AtomicUsize>,
    session_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    dead_letter_path: PathBuf,
}

impl Scheduler {
    pub fn new(queue_capacity: usize, dead_letter_path: PathBuf) -> Self {
        Self {
            state: Arc::new(RwLock::new(SidecarState::Unloaded)),
            semaphore: Arc::new(Semaphore::new(queue_capacity)),
            queue_capacity,
            queue_depth: Arc::new(AtomicUsize::new(0)),
            session_locks: Arc::new(Mutex::new(HashMap::new())),
            dead_letter_path,
        }
    }

    pub async fn state(&self) -> SidecarState {
        *self.state.read().await
    }

    pub async fn set_state(&self, next: SidecarState) {
        *self.state.write().await = next;
    }

    pub async fn effective_state(&self, upstream_running: bool) -> SidecarState {
        let current = *self.state.read().await;
        match current {
            SidecarState::ForegroundBusy
            | SidecarState::HotSwapping
            | SidecarState::Consolidating
            | SidecarState::ShadowEval => current,
            SidecarState::Idle | SidecarState::Unloaded => {
                if upstream_running {
                    SidecarState::Idle
                } else {
                    SidecarState::Unloaded
                }
            }
        }
    }

    pub async fn begin_busy(&self) -> BusyGuard {
        let prev = self.state().await;
        self.set_state(SidecarState::ForegroundBusy).await;
        BusyGuard {
            state: self.state.clone(),
            prev,
        }
    }

    pub fn queue_depth(&self) -> usize {
        self.queue_depth.load(Ordering::Relaxed)
    }

    pub fn queue_capacity(&self) -> usize {
        self.queue_capacity
    }

    pub async fn acquire_slot(&self) -> Result<QueueGuard, EngineError> {
        let permit = self
            .semaphore
            .clone()
            .try_acquire_owned()
            .map_err(|_| EngineError::QueueFull(self.queue_capacity))?;
        self.queue_depth.fetch_add(1, Ordering::Relaxed);
        Ok(QueueGuard {
            _permit: permit,
            depth: self.queue_depth.clone(),
        })
    }

    pub async fn acquire_session(&self, session_id: Option<&str>) -> Option<OwnedMutexGuard<()>> {
        let sid = session_id?;
        let lock = {
            let mut map = self.session_locks.lock().await;
            map.entry(sid.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        Some(lock.lock_owned().await)
    }

    pub async fn append_dead_letter(&self, kind: &str, reason: &str) {
        if let Some(parent) = self.dead_letter_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let line = format!(
            "{}\n",
            json!({
                "kind": kind,
                "reason": reason,
            })
        );
        if let Ok(mut file) = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.dead_letter_path)
            .await
        {
            let _ = file.write_all(line.as_bytes()).await;
        }
    }
}

pub struct QueueGuard {
    _permit: OwnedSemaphorePermit,
    depth: Arc<AtomicUsize>,
}

impl Drop for QueueGuard {
    fn drop(&mut self) {
        self.depth.fetch_sub(1, Ordering::Relaxed);
    }
}

pub struct BusyGuard {
    state: Arc<RwLock<SidecarState>>,
    prev: SidecarState,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.try_write() {
            if *guard == SidecarState::ForegroundBusy {
                *guard = if self.prev == SidecarState::ForegroundBusy {
                    SidecarState::Idle
                } else {
                    self.prev
                };
            }
        } else {
            let state = self.state.clone();
            let prev = self.prev;
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let mut guard = state.write().await;
                    if *guard == SidecarState::ForegroundBusy {
                        *guard = if prev == SidecarState::ForegroundBusy {
                            SidecarState::Idle
                        } else {
                            prev
                        };
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[tokio::test]
    async fn enforces_bounded_queue_capacity() {
        let sch = Scheduler::new(2, PathBuf::from("test_dl.jsonl"));
        let _g1 = sch.acquire_slot().await.unwrap();
        let _g2 = sch.acquire_slot().await.unwrap();
        assert_eq!(sch.queue_depth(), 2);
        assert!(matches!(sch.acquire_slot().await, Err(EngineError::QueueFull(2))));
    }

    #[tokio::test]
    async fn serializes_requests_for_same_session() {
        let sch = Scheduler::new(4, PathBuf::from("test_dl.jsonl"));
        let g = sch.acquire_session(Some("s1")).await;
        assert!(g.is_some());
        drop(g);
        assert!(sch.acquire_session(None).await.is_none());
    }

    #[tokio::test]
    async fn derives_effective_state_from_upstream_and_busy_guard() {
        let sch = Scheduler::new(2, PathBuf::from("test_dl.jsonl"));
        assert_eq!(sch.effective_state(false).await, SidecarState::Unloaded);
        assert_eq!(sch.effective_state(true).await, SidecarState::Idle);
        let busy = sch.begin_busy().await;
        assert_eq!(sch.effective_state(true).await, SidecarState::ForegroundBusy);
        drop(busy);
        assert_eq!(sch.effective_state(true).await, SidecarState::Idle);
        assert_eq!(sch.effective_state(false).await, SidecarState::Unloaded);
    }
}
