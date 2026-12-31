//! Ported from apps/desktop/src/main/app/relaunch.ts (22 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn relaunch_desktop() {
    relaunch_self();
}

pub fn schedule_desktop_relaunch(argv: &[String]) {
    let filtered: Vec<String> = argv
        .iter()
        .skip(1)
        .filter(|arg| arg.as_str() != "--no-pr-preview" && parse_deep_link(arg).is_none())
        .cloned()
        .collect();
    relaunch_with_args(&filtered);
}

fn relaunch_with_args(args: &[String]) {
    relaunch_native_with_args(args);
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
