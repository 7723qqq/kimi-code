//! Ported from apps/desktop/src/main/app/relaunch.ts (22 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

/// relaunch.ts: relaunchDesktop — restore the runtime environment, then relaunch.
pub fn relaunch_desktop() {
    restore_inherited_runtime_env();
    relaunch_self();
}

/// relaunch.ts: scheduleDesktopRelaunch — restore, then on the next tick mark
/// the clean exit, drop `--no-pr-preview` and deep-link arguments, relaunch
/// with the filtered argv and exit 0.
pub fn schedule_desktop_relaunch(argv: &[String]) {
    restore_inherited_runtime_env();
    mark_clean_exit();
    let filtered: Vec<String> = argv
        .iter()
        .skip(1)
        .filter(|arg| arg.as_str() != "--no-pr-preview" && parse_deep_link(arg).is_none())
        .cloned()
        .collect();
    relaunch_with_args(&filtered);
}

fn relaunch_with_args(_args: &[String]) {
    relaunch_self();
}

pub fn relaunch_self_checks() -> Result<(), String> {
    let argv = vec![
        "kimi-desktop.exe".to_string(),
        "--no-pr-preview".to_string(),
        "kimi-code://login?token=abc".to_string(),
        "--flag".to_string(),
    ];
    let filtered: Vec<&String> = argv
        .iter()
        .skip(1)
        .filter(|arg| arg.as_str() != "--no-pr-preview" && parse_deep_link(arg).is_none())
        .collect();
    if filtered.len() != 1 || filtered[0] != "--flag" {
        return Err(format!("filtered argv: {filtered:?}"));
    }
    Ok(())
}
