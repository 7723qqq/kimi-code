//! Ported from apps/desktop/src/main/release/canary.ts (18 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::release::release_channel::{
    is_canary_channel_enabled, is_canary_display, is_canary_version,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanaryInfo {
    pub enabled: bool,
    pub is_canary_build: bool,
    pub is_real_canary_build: bool,
}

/// canary.ts: getCanaryInfo
pub fn get_canary_info(version: &str, is_packaged: bool) -> CanaryInfo {
    CanaryInfo {
        enabled: is_canary_channel_enabled(version, is_packaged),
        is_canary_build: is_canary_display(version, is_packaged),
        is_real_canary_build: is_canary_version(version),
    }
}

pub fn canary_self_checks() -> Result<(), String> {
    let stable = get_canary_info("1.2.3", true);
    if stable.enabled || stable.is_canary_build || stable.is_real_canary_build {
        return Err(format!("stable: {stable:?}"));
    }
    let canary = get_canary_info("1.2.3-canary.7", true);
    if !canary.enabled || !canary.is_canary_build || !canary.is_real_canary_build {
        return Err(format!("canary: {canary:?}"));
    }
    let preview = get_canary_info("1.2.3-preview.1", true);
    if !preview.enabled || preview.is_canary_build || preview.is_real_canary_build {
        return Err(format!("preview: {preview:?}"));
    }
    let dev = get_canary_info("1.2.3", false);
    if !dev.enabled || dev.is_real_canary_build {
        return Err(format!("dev: {dev:?}"));
    }
    Ok(())
}
