// Port of packages/app-client/src/client/promptId.ts.
use std::sync::{Mutex, MutexGuard};
use crate::api::*;
use crate::prelude::random_hex16;

static RECENT_LOCAL_PROMPTS: Mutex<Option<Vec<String>>> = Mutex::new(None);

const RECENT_LOCAL_PROMPTS_MAX: usize = 128;

pub fn newPromptId() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0)
            ^ ((std::process::id() as u64) << 32);
        let mut x = seed | 1;
        for byte in &mut bytes {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *byte = x as u8;
        }
    }
    let mut hex = String::with_capacity(32);
    for byte in bytes {
        hex.push_str(&format!("{byte:02x}"));
    }
    let id = format!("msg_{hex}");
    let mut recent = lock_recent();
    let recent = recent.as_mut().expect("recent prompts initialized");
    recent.push(id.clone());
    if recent.len() > RECENT_LOCAL_PROMPTS_MAX {
        recent.remove(0);
    }
    id
}

pub fn isLocalPromptId(id: &str) -> bool {
    let recent = lock_recent();
    recent
        .as_ref()
        .is_some_and(|known| known.iter().any(|entry| entry == id))
}

pub fn lock_recent() -> MutexGuard<'static, Option<Vec<String>>> {
    let mut guard = match RECENT_LOCAL_PROMPTS.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if guard.is_none() {
        *guard = Some(Vec::new());
    }
    guard
}

pub fn new_prompt_id() -> String {
    // Mirrors the TS client's msg_<32 hex> ids (packages/app-client/src/client/promptId.ts).
    // A millisecond timestamp collides when two prompts land in the same ms (KAP 40927).
    format!("msg_{}", random_hex16())
}
