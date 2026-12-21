//! Port of `packages/app-client/src/composables/chatMcpAuthorization.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};

use serde_json::Value;

use crate::packages::app_client::src::client::promptId::isLocalPromptId;
use crate::packages::app_client::src::lib::oauth_auto_open::DesktopOAuthAutoOpen;
use crate::packages::app_core::src::client::mcp_auth_card::{is_mcp_authorization_url, mcp_auth_card_of, McpAuthPhase, McpAuthRequest};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/chatMcpAuthorization.ts";
pub const TS_LINES: usize = 64;

fn failed_waits() -> &'static Mutex<HashSet<String>> {
    static FAILED: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    FAILED.get_or_init(|| Mutex::new(HashSet::new()))
}

thread_local! {
    static DESKTOP_OPENER: RefCell<Option<Box<dyn FnMut(&str) -> bool>>> = const { RefCell::new(None) };
}

pub fn set_chat_mcp_desktop_opener(opener: Option<Box<dyn FnMut(&str) -> bool>>) {
    DESKTOP_OPENER.with(|slot| *slot.borrow_mut() = opener);
}

pub fn chat_mcp_open_blocked(wait_id: &str) -> bool {
    failed_waits().lock().map(|set| set.contains(wait_id)).unwrap_or(false)
}

fn mark_failed(wait_id: &str, failed: bool) {
    if let Ok(mut set) = failed_waits().lock() {
        if failed { set.insert(wait_id.to_string()); } else { set.remove(wait_id); }
    }
}

fn clear_failed_waits() {
    if let Ok(mut set) = failed_waits().lock() { set.clear(); }
}

pub fn has_chat_mcp_desktop_opener() -> bool {
    DESKTOP_OPENER.with(|slot| slot.borrow().is_some())
}

fn run_open(request: &McpAuthRequest, now_ms: i64, opener: &mut dyn FnMut(&str) -> bool, update_failed: bool) -> bool {
    if request.expires_at <= now_ms || !is_mcp_authorization_url(&request.authorization_url) {
        return false;
    }
    let mut driver = DesktopOAuthAutoOpen::new(|url| url.to_string(), |url| opener(url));
    let opened = driver.open_url(&request.authorization_url, &request.wait_id);
    if update_failed { mark_failed(&request.wait_id, !opened); }
    opened
}

pub fn open_chat_mcp_authorization(request: &McpAuthRequest, now_ms: i64) -> bool {
    if request.expires_at <= now_ms || !is_mcp_authorization_url(&request.authorization_url) {
        return false;
    }
    let opened = DESKTOP_OPENER.with(|slot| {
        let mut borrowed = slot.borrow_mut();
        match borrowed.as_mut() {
            Some(opener) => run_open(request, now_ms, &mut |url| opener(url), false),
            None => false,
        }
    });
    mark_failed(&request.wait_id, !opened);
    opened
}

pub struct ChatMcpAutoOpen {
    observed_set: HashSet<String>,
    observed_order: VecDeque<String>,
}

impl Default for ChatMcpAutoOpen {
    fn default() -> Self { Self::new() }
}

impl ChatMcpAutoOpen {
    pub fn new() -> Self { Self { observed_set: HashSet::new(), observed_order: VecDeque::new() } }

    pub fn observe(&mut self, wait_id: &str) -> bool {
        if !self.observed_set.insert(wait_id.to_string()) { return false; }
        self.observed_order.push_back(wait_id.to_string());
        if self.observed_set.len() > 256 {
            if let Some(first) = self.observed_order.pop_front() {
                self.observed_set.remove(&first);
            }
        }
        true
    }

    pub fn observed_len(&self) -> usize { self.observed_set.len() }

    pub fn on_frame(
        &mut self,
        frame: &Value,
        turn: Option<&Value>,
        foreground: bool,
        has_opener: bool,
        now_ms: i64,
        open_external: &mut dyn FnMut(&str) -> bool,
    ) -> bool {
        if !has_opener { return false; }
        let frame_type = frame.get("type").and_then(Value::as_str);
        if frame_type == Some("turns") {
            if let Some(turns) = frame.get("turns").and_then(Value::as_array) {
                for active in turns {
                    if active.get("status").and_then(Value::as_str) != Some("running") { continue; }
                    if let Some(items) = active.get("items").and_then(Value::as_array) {
                        for item in items {
                            if item.get("type").and_then(Value::as_str) != Some("tool_call") { continue; }
                            if let Some(card) = mcp_auth_card_of(item) {
                                if card.phase == McpAuthPhase::Waiting {
                                    if let Some(request) = card.request {
                                        self.observe(&request.wait_id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return false;
        }
        if frame_type != Some("item.updated") { return false; }
        let fields_present = frame.get("set").and_then(Value::as_object).and_then(|set| set.get("fields"))
            .map(|v| !v.is_null() && v.as_bool() != Some(false))
            .unwrap_or(false);
        if !fields_present { return false; }
        let Some(turn) = turn else { return false; };
        if turn.get("status").and_then(Value::as_str) != Some("running") { return false; }
        let item_id = frame.get("item_id").and_then(Value::as_str);
        let items = turn.get("items").and_then(Value::as_array).map(|v| v.as_slice()).unwrap_or(&[]);
        let item = items.iter().find(|candidate| candidate.get("item_id").and_then(Value::as_str) == item_id);
        let Some(item) = item else { return false; };
        if item.get("type").and_then(Value::as_str) != Some("tool_call") { return false; }
        let Some(card) = mcp_auth_card_of(item) else { return false; };
        if card.phase != McpAuthPhase::Waiting { return false; }
        let Some(request) = card.request else { return false; };
        if !self.observe(&request.wait_id) || !foreground { return false; }
        let opener = items.iter().find(|candidate| {
            candidate.get("type").and_then(Value::as_str) == Some("user_message")
                && candidate.get("placement").and_then(Value::as_str) == Some("opener")
        });
        let opener_matches = opener.and_then(|value| value.get("prompt_ids")).and_then(Value::as_array)
            .map(|ids| ids.iter().filter_map(Value::as_str).any(isLocalPromptId))
            .unwrap_or(false);
        if opener_matches {
            return run_open(&request, now_ms, open_external, true);
        }
        false
    }
}

pub fn create_chat_mcp_auto_open() -> ChatMcpAutoOpen { ChatMcpAutoOpen::new() }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn request(expires_at: i64, url: &str) -> McpAuthRequest {
        McpAuthRequest { server_name: Some("srv".into()), wait_id: "w1".into(), expires_at, authorization_url: url.into() }
    }

    #[core::prelude::v1::test]
    fn open_marks_failed_and_rejects_expired_or_invalid() {
        let _guard = test_lock();
        clear_failed_waits();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let calls_ref = calls.clone();
        let mut opener = move |url: &str| { calls_ref.borrow_mut().push(url.to_string()); false };
        assert!(!run_open(&request(100, "https://auth.example/start"), 100, &mut opener, true));
        assert!(!chat_mcp_open_blocked("w1"));
        assert!(calls.borrow().is_empty());
        assert!(run_open(&request(100, "https://auth.example/start"), 99, &mut |_| true, true));
        assert!(!chat_mcp_open_blocked("w1"));
        assert!(!run_open(&request(100, "https://auth.example/start"), 99, &mut opener, true));
        assert!(chat_mcp_open_blocked("w1"));
        assert!(run_open(&request(100, "https://auth.example/start"), 99, &mut |_| true, true));
        assert!(!chat_mcp_open_blocked("w1"));
        assert!(!run_open(&request(100, "http://evil.example/start"), 0, &mut |_| true, true));
        assert!(!chat_mcp_open_blocked("w1"));
        assert_eq!(*calls.borrow(), vec!["https://auth.example/start"]);
        set_chat_mcp_desktop_opener(Some(Box::new(|_| true)));
        assert!(has_chat_mcp_desktop_opener());
        assert!(open_chat_mcp_authorization(&request(1000, "https://auth.example/start"), 50));
        assert!(!chat_mcp_open_blocked("w1"));
        set_chat_mcp_desktop_opener(None);
        assert!(!has_chat_mcp_desktop_opener());
        assert!(!open_chat_mcp_authorization(&request(1000, "https://auth.example/start"), 50));
        assert!(chat_mcp_open_blocked("w1"));
    }

    fn waiting_item() -> Value {
        json!({
            "type": "tool_call",
            "item_id": "item1",
            "name": "mcp__srv__auth",
            "status": "running",
            "stage": "executing",
            "display": { "kind": "generic", "detail": { "kind": "mcp_oauth", "serverName": "srv" } },
            "fields": {
                "mcp.oauth.authorization_url": { "serverName": "srv", "waitId": "w1", "authorizationUrl": "https://auth.example/start", "expiresAt": 1000 }
            }
        })
    }

    #[core::prelude::v1::test]
    fn frame_observation_and_opener_rules() {
        let _guard = test_lock();
        clear_failed_waits();
        let mut auto = create_chat_mcp_auto_open();
        let frame_turns = json!({ "type": "turns", "turns": [{ "status": "running", "items": [waiting_item()] }] });
        let mut called = 0;
        assert!(!auto.on_frame(&frame_turns, None, true, true, 100, &mut |_| { called += 1; true }));
        assert_eq!(auto.observed_len(), 1);
        assert_eq!(called, 0);
        let frame = json!({ "type": "item.updated", "item_id": "item1", "set": { "fields": {} } });
        let turn_bg = json!({ "status": "running", "items": [waiting_item(), { "type": "user_message", "placement": "opener", "prompt_ids": [isLocalPromptSample()] }] });
        assert!(!auto.on_frame(&frame, Some(&turn_bg), false, true, 100, &mut |_| { called += 1; true }));
        assert_eq!(called, 0);
        // observed already from turns frame: subsequent item.updated does not open
        assert!(!auto.on_frame(&frame, Some(&turn_bg), true, true, 100, &mut |_| { called += 1; true }));
        assert_eq!(called, 0);

        let mut auto2 = create_chat_mcp_auto_open();
        // foreground false still marks observed
        assert!(!auto2.on_frame(&frame, Some(&turn_bg), false, true, 100, &mut |_| { called += 1; true }));
        assert_eq!(auto2.observed_len(), 1);
        let mut auto3 = create_chat_mcp_auto_open();
        let mut urls = Vec::new();
        assert!(auto3.on_frame(&frame, Some(&turn_bg), true, true, 100, &mut |url| { urls.push(url.to_string()); true }));
        assert_eq!(urls, vec!["https://auth.example/start"]);
        assert_eq!(called, 0);
        // no opener
        let mut auto4 = create_chat_mcp_auto_open();
        assert!(!auto4.on_frame(&frame, Some(&turn_bg), true, false, 100, &mut |_| { called += 1; true }));
        assert_eq!(auto4.observed_len(), 0);
        // capacity evicts oldest
        let mut auto5 = create_chat_mcp_auto_open();
        for i in 0..257 { auto5.observe(&format!("id{i}")); }
        assert_eq!(auto5.observed_len(), 256);
        assert!(auto5.observe("id0"));
        assert!(auto5.observe("id1"));
    }

    fn isLocalPromptSample() -> String {
        crate::packages::app_client::src::client::promptId::newPromptId()
    }
}
