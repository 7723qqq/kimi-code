//! Ported from apps/desktop/src/main/app/uncaught-error-notice.ts (13 lines).
//! The TS module installs a dialog callback through diagnostics/log.ts; the
//! Rust port keeps the same stable-channel guard and exposes the hook.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::OnceLock;

pub type UncaughtErrorNotice = Box<dyn Fn(&str, &str) + Send + Sync>;

static NOTICE_HOOK: OnceLock<UncaughtErrorNotice> = OnceLock::new();

/// diagnostics/log.ts: setUncaughtErrorNotice
pub fn set_uncaught_error_notice(hook: UncaughtErrorNotice) {
    let _ = NOTICE_HOOK.set(hook);
}

/// diagnostics/log.ts: the installed hook, if any.
pub fn uncaught_error_notice() -> Option<&'static UncaughtErrorNotice> {
    NOTICE_HOOK.get()
}

/// uncaught-error-notice.ts: installUncaughtErrorNotice — stable builds show no
/// notice; every other channel registers the callback.
pub fn install_uncaught_error_notice(is_stable: bool, hook: UncaughtErrorNotice) -> bool {
    if is_stable {
        return false;
    }
    set_uncaught_error_notice(hook);
    true
}

pub fn uncaught_error_notice_self_checks() -> Result<(), String> {
    if launch_channel_name() != "stable" && launch_channel_name() != "canary" && launch_channel_name() != "preview" && launch_channel_name() != "dev" {
        return Err("launch channel name".into());
    }
    let installed = install_uncaught_error_notice(true, Box::new(|_, _| {}));
    if installed {
        return Err("stable must not install".into());
    }
    if uncaught_error_notice().is_some() {
        return Err("stable must leave the hook empty".into());
    }
    Ok(())
}
