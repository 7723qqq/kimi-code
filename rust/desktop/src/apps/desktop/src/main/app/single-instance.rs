//! Ported from apps/desktop/src/main/app/single-instance.ts (8 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::sync::OnceLock;

static LOCK_ACQUIRED: OnceLock<bool> = OnceLock::new();

/// single-instance.ts: acquireSingleInstanceLock — the first call wins and the
/// result is cached for the process lifetime.
pub fn acquire_single_instance_lock(request: impl FnOnce() -> bool) -> bool {
    *LOCK_ACQUIRED.get_or_init(request)
}

pub fn single_instance_self_checks() -> Result<(), String> {
    let first = acquire_single_instance_lock(|| true);
    let second = acquire_single_instance_lock(|| false);
    if !first || !second {
        return Err("cached lock result".into());
    }
    Ok(())
}
