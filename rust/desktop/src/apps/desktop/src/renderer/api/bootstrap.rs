//! Port of apps/desktop/src/renderer/api/bootstrap.ts.
//!
//! The TS module builds the single `KimiWebApi` instance from the config
//! and exposes it through `getKimiWebApi()`. The Rust twin keeps the same
//! singleton contract: the API handle is a lazily-created shared value.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::apps::desktop::src::renderer::api::config::{
    read_kimi_api_config, KimiApiConfig,
};
use std::sync::Mutex;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/api/bootstrap.ts";

#[derive(Clone, Debug)]
pub struct KimiWebApi {
    pub config: KimiApiConfig,
    disposed: Arc<AtomicBool>,
}

impl KimiWebApi {
    pub fn dispose(&self) {
        self.disposed.store(true, Ordering::Relaxed);
    }
    pub fn is_disposed(&self) -> bool {
        self.disposed.load(Ordering::Relaxed)
    }
}

static API: OnceLock<Mutex<KimiWebApi>> = OnceLock::new();

fn create_api() -> KimiWebApi {
    let config = read_kimi_api_config(None, None, None, true);
    KimiWebApi {
        config,
        disposed: Arc::new(AtomicBool::new(false)),
    }
}

/// The shared API handle (equivalent to the TS `export const api`).
pub fn api() -> KimiWebApi {
    API.get_or_init(|| Mutex::new(create_api()))
        .lock()
        .unwrap()
        .clone()
}

pub fn get_kimi_web_api() -> KimiWebApi {
    api()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn singleton_uses_desktop_identity() {
        let handle = get_kimi_web_api();
        assert_eq!(handle.config.client_name, "kimi-code-desktop");
        assert_eq!(handle.config.client_ui_mode, "desktop");
        handle.dispose();
        assert!(get_kimi_web_api().is_disposed());
    }
}