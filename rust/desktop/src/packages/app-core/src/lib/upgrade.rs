//! Port of `packages/app-core/src/lib/upgrade.ts`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub fn semver_valid(v: &str) -> Option<Vec<u64>> {
    let core = v.trim().trim_start_matches('v').split('-').next().unwrap_or("");
    let core = core.split('+').next().unwrap_or("");
    if core.is_empty() {
        return None;
    }
    let mut parts: Vec<u64> = Vec::new();
    for p in core.split('.') {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(p.parse::<u64>().ok()?);
    }
    Some(parts)
}

pub fn semver_lt(a: &str, b: &str) -> Option<bool> {
    let (pa, pb) = (semver_valid(a)?, semver_valid(b)?);
    let n = pa.len().max(pb.len());
    for i in 0..n {
        let (x, y) = (pa.get(i).copied().unwrap_or(0), pb.get(i).copied().unwrap_or(0));
        if x != y {
            return Some(x < y);
        }
    }
    Some(false)
}
