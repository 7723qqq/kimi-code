//! Port of apps/desktop/src/backend/auth.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/backend/auth.ts";

#[derive(Clone, Debug)]
pub struct DesktopBackendAuth {
    home_dir: String,
    launch_secret: String,
    cache: Arc<Mutex<Option<TokenCache>>>,
}

#[derive(Clone, Debug)]
struct TokenCache {
    token: String,
    mtime_ms: u128,
    ino: u64,
}

pub fn server_token_path(home_dir: &str) -> PathBuf {
    Path::new(home_dir).join("server.token")
}

/// Constant-time byte comparison, mirroring `timingSafeMatch`.
pub fn timing_safe_match(candidate: &str, expected: &str) -> bool {
    let a = candidate.as_bytes();
    let b = expected.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for i in 0..a.len() {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

#[cfg(unix)]
fn token_permissions_ok(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (metadata.mode() & 0o077) == 0
}

#[cfg(not(unix))]
fn token_permissions_ok(_metadata: &std::fs::Metadata) -> bool {
    true
}

fn file_ino(metadata: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.ino()
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        0
    }
}

impl DesktopBackendAuth {
    pub fn create(home_dir: impl Into<String>, launch_secret: impl Into<String>) -> Self {
        Self {
            home_dir: home_dir.into(),
            launch_secret: launch_secret.into(),
            cache: Arc::new(Mutex::new(None)),
        }
    }

    fn current_token(&self) -> Option<String> {
        let path = server_token_path(&self.home_dir);
        let metadata = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(_) => {
                if let Ok(mut slot) = self.cache.lock() {
                    *slot = None;
                }
                return None;
            }
        };
        if !token_permissions_ok(&metadata) {
            if let Ok(mut slot) = self.cache.lock() {
                *slot = None;
            }
            return None;
        }
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let ino = file_ino(&metadata);
        if let Ok(slot) = self.cache.lock() {
            if let Some(cache) = slot.as_ref() {
                if cache.mtime_ms == mtime_ms && cache.ino == ino {
                    return Some(cache.token.clone());
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(&path) {
            let token = text.trim().to_string();
            if !token.is_empty() {
                if let Ok(mut slot) = self.cache.lock() {
                    *slot = Some(TokenCache {
                        token: token.clone(),
                        mtime_ms,
                        ino,
                    });
                }
            }
        }
        self.cache
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(|c| c.token.clone()))
    }

    pub fn get_token(&self) -> String {
        self.current_token().unwrap_or_default()
    }

    pub fn is_valid(&self, candidate: &str) -> bool {
        if candidate.is_empty() {
            return false;
        }
        if !self.launch_secret.is_empty() && timing_safe_match(candidate, &self.launch_secret) {
            return true;
        }
        match self.current_token() {
            Some(token) => timing_safe_match(candidate, &token),
            None => false,
        }
    }
}

pub fn create_desktop_auth_token_service(
    home_dir: &str,
    launch_secret: &str,
) -> DesktopBackendAuth {
    DesktopBackendAuth::create(home_dir, launch_secret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::uuid_v4_string;

    #[core::prelude::v1::test]
    fn timing_safe_match_compares_equal_lengths() {
        assert!(timing_safe_match("abc", "abc"));
        assert!(!timing_safe_match("abc", "abd"));
        assert!(!timing_safe_match("abc", "abcd"));
    }

    #[core::prelude::v1::test]
    fn launch_secret_is_accepted_and_token_file_read() {
        let dir = std::env::temp_dir().join(format!("kimi-auth-{}", uuid_v4_string()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.token"), "  file-token\n").unwrap();
        let auth = create_desktop_auth_token_service(dir.to_string_lossy().as_ref(), "secret");
        assert!(auth.is_valid("secret"));
        assert!(auth.is_valid("file-token"));
        assert!(!auth.is_valid(""));
        assert!(!auth.is_valid("nope"));
        assert_eq!(auth.get_token(), "file-token");
        let _ = std::fs::remove_dir_all(&dir);
    }
}