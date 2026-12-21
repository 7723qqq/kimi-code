//! Port of `packages/app-client/src/client/sideChatDrafts.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
use std::collections::BTreeMap;
use std::sync::Mutex;
pub const TS_SOURCE: &str = "packages/app-client/src/client/sideChatDrafts.ts";
pub const TS_LINES: usize = 3;
static DRAFTS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
pub fn side_chat_drafts() -> Vec<(String, String)> {
    DRAFTS.lock().unwrap().iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}
pub fn set_side_chat_draft(id: &str, text: &str) {
    DRAFTS.lock().unwrap().insert(id.to_string(), text.to_string());
}
pub fn remove_side_chat_draft(id: &str) {
    DRAFTS.lock().unwrap().remove(id);
}