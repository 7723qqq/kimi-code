use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

pub struct GpuLease {
    file: File,
    path: PathBuf,
    holder_path: PathBuf,
}

impl GpuLease {
    pub fn lock_path(device_idx: i32) -> PathBuf {
        let base = std::env::var("LOCALAPPDATA")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| PathBuf::from(s).join("kimi-code"))
            .unwrap_or_else(|| std::env::temp_dir().join("kimi-code"));
        base.join(format!("spark-cuda-gpu{device_idx}.lock"))
    }

    fn holder_path_for(lock_path: &Path) -> PathBuf {
        let mut os = lock_path.as_os_str().to_os_string();
        os.push(".holder");
        PathBuf::from(os)
    }

    pub fn acquire(device_idx: i32, owner: &str) -> Result<Self, String> {
        Self::acquire_at(Self::lock_path(device_idx), owner)
    }

    pub fn acquire_at(path: PathBuf, owner: &str) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create GPU lock dir {}: {e}", parent.display()))?;
        }
        let holder_path = Self::holder_path_for(&path);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|e| format!("failed to open GPU lock file {}: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {
                let info = format!("pid={}\nowner={owner}\n", std::process::id());
                let _ = fs::write(&holder_path, info);
                Ok(Self {
                    file,
                    path,
                    holder_path,
                })
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                let detail = fs::read_to_string(&holder_path)
                    .unwrap_or_default()
                    .trim()
                    .replace('\n', ", ")
                    .replace('\r', "");
                let suffix = if detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({detail})")
                };
                Err(format!(
                    "GPU lock busy at {}{suffix}: another spark-cuda process is using the GPU; refuse concurrent load to prevent VRAM OOM",
                    path.display()
                ))
            }
            Err(std::fs::TryLockError::Error(e)) => Err(format!(
                "failed to acquire GPU lock {}: {e}",
                path.display()
            )),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for GpuLease {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.holder_path);
        let _ = self.file.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::GpuLease;

    #[test]
    fn gpu_lease_blocks_second_holder_and_releases_on_drop() {
        let p = std::env::temp_dir().join(format!(
            "spark_cuda_gpu_lease_test_{}.lock",
            std::process::id()
        ));
        let hp = GpuLease::holder_path_for(&p);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&hp);
        let first = GpuLease::acquire_at(p.clone(), "owner-a").expect("first lease");
        let err = GpuLease::acquire_at(p.clone(), "owner-b")
            .err()
            .expect("second lease must fail");
        assert!(err.contains("GPU lock busy"), "unexpected err: {err}");
        assert!(err.contains("owner-a"), "missing holder metadata: {err}");
        drop(first);
        assert!(!hp.exists(), "holder metadata must be cleaned on drop");
        let second = GpuLease::acquire_at(p.clone(), "owner-b").expect("lease after drop");
        assert_eq!(second.path(), p.as_path());
        drop(second);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&hp);
    }
}
