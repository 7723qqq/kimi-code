//! Ported from apps/desktop/src/main/app/quit-confirm.ts (413 lines).
//! Strings come from packages/app-i18n/src/locales/{zh,en}/app.ts; the dialog
//! rendering stays UI-side, this module owns the payload parsing, the strings
//! table and the pending-request state machine.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::sync::Mutex;

pub const BUSY_SESSIONS_QUERY_TIMEOUT_MS: u64 = 1_500;
pub const RENDERER_CONFIRM_TIMEOUT_MS: u64 = 12_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitLocale {
    Zh,
    En,
}

impl QuitLocale {
    pub fn from_tag(tag: &str) -> Self {
        if tag.to_ascii_lowercase().starts_with("zh") {
            Self::Zh
        } else {
            Self::En
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitConfirmStrings {
    pub title: &'static str,
    pub detail: &'static str,
    pub detail_remote_control: &'static str,
    pub detail_both: &'static str,
    pub cancel: &'static str,
    pub quit: &'static str,
    pub update_title: &'static str,
    pub update_detail: &'static str,
    pub update_detail_sessions: &'static str,
    pub update_more_sessions: &'static str,
    pub update_detail_remote_control: &'static str,
    pub update_continue_sessions: &'static str,
    pub update_confirm: &'static str,
}

pub const ZH_STRINGS: QuitConfirmStrings = QuitConfirmStrings {
    title: "退出 Kimi Code？",
    detail: "还有会话在进行，退出会中断它们。",
    detail_remote_control: "远程控制正在运行，退出客户端会停止远程控制",
    detail_both: "还有会话在进行，退出会中断它们；远程控制正在运行，退出客户端会停止远程控制",
    cancel: "取消",
    quit: "退出",
    update_title: "重启并更新 Kimi Code？",
    update_detail: "还有会话在进行，重启会中断它们。",
    update_detail_sessions: "以下会话正在进行，重启会中断它们：",
    update_more_sessions: "以及其他 {count} 个会话",
    update_detail_remote_control: "远程控制正在运行，重启会中断远程控制",
    update_continue_sessions: "重启后继续这些会话",
    update_confirm: "重启并更新",
};

pub const EN_STRINGS: QuitConfirmStrings = QuitConfirmStrings {
    title: "Quit Kimi Code?",
    detail: "Sessions are still in progress on this machine and will be interrupted if you quit.",
    detail_remote_control: "Remote Control is running. Quitting the app will stop it",
    detail_both: "Sessions are still in progress and will be interrupted. Remote Control is also running — quitting the app will stop it",
    cancel: "Cancel",
    quit: "Quit",
    update_title: "Restart and update Kimi Code?",
    update_detail: "Sessions are still in progress on this machine and will be interrupted by the restart.",
    update_detail_sessions: "These sessions are still in progress and will be interrupted by the restart:",
    update_more_sessions: "and {count} more",
    update_detail_remote_control: "Remote Control is running and will be interrupted by the restart",
    update_continue_sessions: "Continue these sessions after restart",
    update_confirm: "Restart & Update",
};

/// quit-confirm.ts: quitConfirmStrings
pub fn quit_confirm_strings(locale: QuitLocale) -> &'static QuitConfirmStrings {
    match locale {
        QuitLocale::Zh => &ZH_STRINGS,
        QuitLocale::En => &EN_STRINGS,
    }
}

/// quit-confirm.ts: hasBusySession — `{data:{items:[...]}}` with a non-empty list.
pub fn has_busy_session(payload: &Value) -> bool {
    payload
        .get("data")
        .and_then(|data| data.get("items"))
        .and_then(|items| items.as_array())
        .map(|items| !items.is_empty())
        .unwrap_or(false)
}

/// quit-confirm.ts: parseRemoteControlEnabled — `code === 0` plus the
/// enabled/state pair.
pub fn parse_remote_control_enabled(payload: &Value) -> Option<bool> {
    if payload.get("code")?.as_i64()? != 0 {
        return None;
    }
    let data = payload.get("data")?;
    let enabled = data.get("enabled").and_then(|v| v.as_bool());
    let state = data.get("state").and_then(|v| v.as_str());
    if enabled == Some(true) && state == Some("on") {
        return Some(true);
    }
    if state == Some("starting") {
        return Some(true);
    }
    if enabled == Some(false) && matches!(state, Some("off") | Some("stopping")) {
        return Some(false);
    }
    None
}

/// quit-confirm.ts: busySessionsUrl
pub fn busy_sessions_url(origin: &str) -> String {
    format!("{}/api/v1/sessions?busy=true&page_size=1&archived=all", origin.trim_end_matches('/'))
}

/// quit-confirm.ts: remoteControlStatusUrl
pub fn remote_control_status_url(origin: &str) -> String {
    format!("{}/api/v1/remote-control", origin.trim_end_matches('/'))
}

/// quit-confirm.ts: the quit/update prompt shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitConfirmPrompt {
    pub purpose: String,
    pub session_titles: Vec<String>,
    pub running_session_ids: Vec<String>,
    pub remote_control: bool,
}

/// quit-confirm.ts: offersSessionContinue
pub fn offers_session_continue(prompt: &QuitConfirmPrompt) -> bool {
    prompt.purpose == "update" && !prompt.running_session_ids.is_empty()
}

/// quit-confirm.ts: sessionsToContinue
pub fn sessions_to_continue(prompt: &QuitConfirmPrompt, checked: bool) -> Vec<String> {
    if checked && offers_session_continue(prompt) {
        prompt.running_session_ids.clone()
    } else {
        Vec::new()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitConfirmChoice {
    Quit,
    Cancel,
    Unavailable,
}

impl QuitConfirmChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Cancel => "cancel",
            Self::Unavailable => "unavailable",
        }
    }
}

struct PendingConfirm {
    request_id: Option<u64>,
    resolve: Option<Box<dyn FnMut(QuitConfirmChoice, bool) + Send>>,
    seq: u64,
}

fn pending() -> &'static Mutex<PendingConfirm> {
    static STATE: std::sync::OnceLock<Mutex<PendingConfirm>> = std::sync::OnceLock::new();
    STATE.get_or_init(|| Mutex::new(PendingConfirm { request_id: None, resolve: None, seq: 0 }))
}

/// quit-confirm.ts: beginQuitConfirm — registers the pending request and
/// returns its id.
pub fn begin_quit_confirm(request_id: Option<u64>, resolve: impl FnMut(QuitConfirmChoice, bool) + Send + 'static) -> u64 {
    let mut state = pending().lock().unwrap();
    state.seq += 1;
    state.request_id = request_id.or(Some(state.seq));
    state.resolve = Some(Box::new(resolve));
    state.request_id.unwrap_or(state.seq)
}

/// quit-confirm.ts: resolveQuitConfirmResponse — a stale request id is ignored.
pub fn resolve_quit_confirm_response(choice: QuitConfirmChoice, request_id: Option<u64>, continue_sessions: bool) -> bool {
    let mut state = pending().lock().unwrap();
    if let (Some(expected), Some(request_id)) = (state.request_id, request_id) {
        if expected != request_id {
            return false;
        }
    }
    let resolve = state.resolve.take();
    state.request_id = None;
    drop(state);
    if let Some(mut resolve) = resolve {
        resolve(choice, continue_sessions);
    }
    true
}

/// quit-confirm.ts: the main-window-gone / close-interceptor paths.
pub fn cancel_pending_quit_confirm() -> Option<u64> {
    let mut state = pending().lock().unwrap();
    let request_id = state.request_id.take();
    let resolve = state.resolve.take();
    drop(state);
    if let Some(mut resolve) = resolve {
        resolve(QuitConfirmChoice::Cancel, false);
    }
    request_id
}

pub fn has_pending_quit_confirm() -> bool {
    pending().lock().unwrap().request_id.is_some()
}

pub fn quit_confirm_self_checks() -> Result<(), String> {
    if quit_confirm_strings(QuitLocale::Zh).title != "退出 Kimi Code？" {
        return Err("zh title".into());
    }
    if quit_confirm_strings(QuitLocale::En).update_confirm != "Restart & Update" {
        return Err("en update confirm".into());
    }
    if QuitLocale::from_tag("zh-CN") != QuitLocale::Zh || QuitLocale::from_tag("en-US") != QuitLocale::En {
        return Err("locale tag".into());
    }
    if !has_busy_session(&json!({"data":{"items":[{"id":"a"}]}})) {
        return Err("busy".into());
    }
    for bad in [json!(null), json!([]), json!({}), json!({"data":null}), json!({"data":{"items":[]}}), json!({"data":{"items":null}})] {
        if has_busy_session(&bad) {
            return Err(format!("should not be busy: {bad}"));
        }
    }
    if parse_remote_control_enabled(&json!({"code":0,"data":{"enabled":true,"state":"on"}})) != Some(true) {
        return Err("enabled on".into());
    }
    if parse_remote_control_enabled(&json!({"code":0,"data":{"enabled":false,"state":"starting"}})) != Some(true) {
        return Err("starting".into());
    }
    if parse_remote_control_enabled(&json!({"code":0,"data":{"enabled":false,"state":"off"}})) != Some(false) {
        return Err("off".into());
    }
    if parse_remote_control_enabled(&json!({"code":0,"data":{"enabled":false,"state":"stopping"}})) != Some(false) {
        return Err("stopping".into());
    }
    for bad in [
        json!({"code":1,"data":{"enabled":true,"state":"on"}}),
        json!({"code":0,"data":{"enabled":true,"state":"off"}}),
        json!({"code":0,"data":{"enabled":false,"state":"on"}}),
        json!({"code":0}),
        json!({}),
    ] {
        if parse_remote_control_enabled(&bad).is_some() {
            return Err(format!("should be undefined: {bad}"));
        }
    }
    if busy_sessions_url("http://h/") != "http://h/api/v1/sessions?busy=true&page_size=1&archived=all" {
        return Err("busy url".into());
    }
    if remote_control_status_url("http://h") != "http://h/api/v1/remote-control" {
        return Err("rc url".into());
    }
    let update = QuitConfirmPrompt {
        purpose: "update".into(),
        session_titles: vec!["a".into()],
        running_session_ids: vec!["s1".into()],
        remote_control: false,
    };
    if !offers_session_continue(&update) || sessions_to_continue(&update, true) != vec!["s1".to_string()] {
        return Err("update continue".into());
    }
    if !sessions_to_continue(&update, false).is_empty() {
        return Err("unchecked".into());
    }
    let quit = QuitConfirmPrompt { purpose: "quit".into(), ..update.clone() };
    if offers_session_continue(&quit) || !sessions_to_continue(&quit, true).is_empty() {
        return Err("quit purpose".into());
    }
    let no_sessions = QuitConfirmPrompt { running_session_ids: vec![], ..update.clone() };
    if offers_session_continue(&no_sessions) {
        return Err("no sessions".into());
    }
    let seen = std::sync::Arc::new(Mutex::new(Vec::<(QuitConfirmChoice, bool)>::new()));
    let sink = seen.clone();
    let id = begin_quit_confirm(Some(7), move |choice, cont| sink.lock().unwrap().push((choice, cont)));
    if id != 7 || !has_pending_quit_confirm() {
        return Err("begin".into());
    }
    if resolve_quit_confirm_response(QuitConfirmChoice::Quit, Some(8), false) {
        return Err("stale id must be ignored".into());
    }
    if !resolve_quit_confirm_response(QuitConfirmChoice::Quit, Some(7), true) {
        return Err("resolve".into());
    }
    if has_pending_quit_confirm() {
        return Err("resolved must clear".into());
    }
    if seen.lock().unwrap().as_slice() != [(QuitConfirmChoice::Quit, true)] {
        return Err("resolve payload".into());
    }
    let id = begin_quit_confirm(None, |_, _| {});
    if id == 0 {
        return Err("auto id".into());
    }
    if cancel_pending_quit_confirm() != Some(id) {
        return Err("cancel id".into());
    }
    if cancel_pending_quit_confirm().is_some() {
        return Err("cancel twice".into());
    }
    Ok(())
}
