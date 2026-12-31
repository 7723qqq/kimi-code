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
    pub restart_title: &'static str,
    pub restart_confirm: &'static str,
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
    restart_title: "重启 Kimi Code？",
    restart_confirm: "重启",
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
    restart_title: "Restart Kimi Code?",
    restart_confirm: "Restart",
    update_title: "Restart and update Kimi Code?",
    update_detail: "Sessions are still in progress on this machine and will be interrupted by the restart.",
    update_detail_sessions: "These sessions are still in progress and will be interrupted by the restart:",
    update_more_sessions: "and {count} more",
    update_detail_remote_control: "Remote Control is running and will be interrupted by the restart",
    update_continue_sessions: "Continue these sessions after restart",
    update_confirm: "Restart & Update",
};

static QUIT_CONFIRM_LOCALE: std::sync::OnceLock<Mutex<Option<QuitLocale>>> =
    std::sync::OnceLock::new();

pub fn set_quit_confirm_locale(locale: Option<QuitLocale>) {
    *QUIT_CONFIRM_LOCALE.get_or_init(|| Mutex::new(None)).lock().unwrap() = locale;
}

pub fn effective_quit_confirm_locale(fallback_tag: &str) -> QuitLocale {
    QUIT_CONFIRM_LOCALE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap()
        .unwrap_or_else(|| QuitLocale::from_tag(fallback_tag))
}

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

pub trait QuitConfirmHost {
    fn request_json(&mut self, _url: &str, _token: Option<&str>) -> Result<Value, String> {
        Ok(Value::Null)
    }
    fn list_busy_sessions(&mut self, _origin: &str, _token: Option<&str>) -> Result<Vec<(String, String, bool)>, String> {
        Ok(Vec::new())
    }
    fn embedded_server_origin(&self) -> Option<String> {
        None
    }
    fn desktop_server_secret(&self) -> Option<String> {
        None
    }
    fn set_remote_control_previous_enabled(&mut self, _enabled: bool) {}
    fn track_event(&mut self, _action: &str) {}
    fn log_warn(&mut self, _message: &str) {}
    fn renderer_ready(&self) -> bool {
        true
    }
    fn renderer_unresponsive(&self) -> bool {
        false
    }
    fn show_in_app_dialog(&mut self, _request_id: u64, _prompt: &QuitConfirmPrompt) -> Option<(QuitConfirmChoice, bool)> {
        None
    }
    fn show_native_dialog(&mut self, _title: &str, _detail: &str, _buttons: &[&str], _checkbox_label: Option<&str>) -> Option<(usize, bool)> {
        Some((0, false))
    }
}

pub fn track_quit_confirmation(host: &mut dyn QuitConfirmHost, action: &str) {
    host.track_event(action);
}

pub fn warn_query_failed(host: &mut dyn QuitConfirmHost, error: &str) {
    host.log_warn(&format!("[kimi-desktop] quit confirmation: quit-block query failed ({error})"));
}

pub fn request_json(host: &mut dyn QuitConfirmHost, url: &str, token: Option<&str>) -> Option<Value> {
    match host.request_json(url, token) {
        Ok(v) => Some(v),
        Err(err) => {
            warn_query_failed(host, &err);
            None
        }
    }
}

pub fn list_sessions_to_show(host: &mut dyn QuitConfirmHost, origin: &str, token: Option<&str>) -> Vec<(String, String, bool)> {
    match host.list_busy_sessions(origin, token) {
        Ok(list) => list,
        Err(err) => {
            warn_query_failed(host, &err);
            Vec::new()
        }
    }
}

pub fn query_busy_sessions(
    host: &mut dyn QuitConfirmHost,
    origin: &str,
    token: Option<&str>,
    purpose: &str,
) -> (bool, Vec<(String, String, bool)>) {
    let payload = request_json(host, &busy_sessions_url(origin), token);
    let sessions = if purpose != "quit" {
        list_sessions_to_show(host, origin, token)
    } else {
        Vec::new()
    };
    let busy = payload.as_ref().map(has_busy_session).unwrap_or(false) || !sessions.is_empty();
    (busy, sessions)
}

pub fn query_quit_prompt_with_reasons(
    host: &mut dyn QuitConfirmHost,
    origin: &str,
    token: Option<&str>,
    purpose: &str,
) -> (QuitConfirmPrompt, Vec<String>) {
    let (busy, sessions) = query_busy_sessions(host, origin, token, purpose);
    let rc_payload = request_json(host, &remote_control_status_url(origin), token);
    let mut reasons = Vec::new();
    if busy {
        reasons.push("busy".to_string());
    }
    let mut remote_control = false;
    if let Some(enabled) = rc_payload.as_ref().and_then(parse_remote_control_enabled) {
        host.set_remote_control_previous_enabled(enabled);
        if enabled {
            remote_control = true;
            reasons.push("remote-control".to_string());
        }
    }
    let running: Vec<(String, String)> = sessions
        .into_iter()
        .filter(|(_, _, turn_running)| *turn_running)
        .map(|(id, title, _)| (id, title))
        .collect();
    (
        QuitConfirmPrompt {
            purpose: purpose.to_string(),
            session_titles: running.iter().map(|(_, t)| t.clone()).collect(),
            running_session_ids: running.into_iter().map(|(id, _)| id).collect(),
            remote_control,
        },
        reasons,
    )
}

pub fn query_quit_prompt(
    host: &mut dyn QuitConfirmHost,
    origin: &str,
    token: Option<&str>,
    purpose: &str,
) -> QuitConfirmPrompt {
    query_quit_prompt_with_reasons(host, origin, token, purpose).0
}

pub fn quit_confirm_detail(locale: QuitLocale, reasons: &[String]) -> String {
    let strings = quit_confirm_strings(locale);
    let busy = reasons.iter().any(|r| r == "busy");
    let rc = reasons.iter().any(|r| r == "remote-control");
    if busy && rc {
        strings.detail_both.to_string()
    } else if rc {
        strings.detail_remote_control.to_string()
    } else {
        strings.detail.to_string()
    }
}

pub fn update_restart_detail(locale: QuitLocale, prompt: &QuitConfirmPrompt) -> String {
    let strings = quit_confirm_strings(locale);
    if !prompt.session_titles.is_empty() {
        let shown: Vec<&str> = prompt.session_titles.iter().take(3).map(String::as_str).collect();
        let mut msg = format!("{}\n{}", strings.update_detail_sessions, shown.join("\n"));
        if prompt.session_titles.len() > 3 {
            let extra = strings
                .update_more_sessions
                .replace("{count}", &(prompt.session_titles.len() - 3).to_string());
            msg.push_str(&format!("\n{extra}"));
        }
        return msg;
    }
    if prompt.remote_control {
        strings.update_detail_remote_control.to_string()
    } else {
        strings.update_detail.to_string()
    }
}

fn prompt_reasons(prompt: &QuitConfirmPrompt) -> Vec<String> {
    let mut reasons = Vec::new();
    if !prompt.session_titles.is_empty() || !prompt.running_session_ids.is_empty() {
        reasons.push("busy".to_string());
    }
    if prompt.remote_control {
        reasons.push("remote-control".to_string());
    }
    reasons
}

pub fn quit_confirm_dialog_options(locale: QuitLocale, prompt: &QuitConfirmPrompt) -> Value {
    let strings = quit_confirm_strings(locale);
    let checkbox_label = if offers_session_continue(prompt) {
        Some(strings.update_continue_sessions)
    } else {
        None
    };
    let message = match prompt.purpose.as_str() {
        "update" => strings.update_title,
        "restart" => strings.restart_title,
        _ => strings.title,
    };
    let confirm_label = match prompt.purpose.as_str() {
        "update" => strings.update_confirm,
        "restart" => strings.restart_confirm,
        _ => strings.quit,
    };
    let detail = if prompt.purpose == "quit" {
        let reasons = prompt_reasons(prompt);
        quit_confirm_detail(locale, &reasons)
    } else {
        update_restart_detail(locale, prompt)
    };
    serde_json::json!({
        "type": "warning",
        "message": message,
        "detail": detail,
        "buttons": [strings.cancel, confirm_label],
        "defaultId": 0,
        "cancelId": 0,
        "noLink": true,
        "checkboxLabel": checkbox_label,
        "checkboxChecked": checkbox_label.is_some(),
    })
}

pub fn confirm_quit_native(
    host: &mut dyn QuitConfirmHost,
    locale: QuitLocale,
    prompt: &QuitConfirmPrompt,
) -> Option<(bool, Vec<String>)> {
    let strings = quit_confirm_strings(locale);
    let message = match prompt.purpose.as_str() {
        "update" => strings.update_title,
        "restart" => strings.restart_title,
        _ => strings.title,
    };
    let confirm_label = match prompt.purpose.as_str() {
        "update" => strings.update_confirm,
        "restart" => strings.restart_confirm,
        _ => strings.quit,
    };
    let detail = if prompt.purpose == "quit" {
        let reasons = prompt_reasons(prompt);
        quit_confirm_detail(locale, &reasons)
    } else {
        update_restart_detail(locale, prompt)
    };
    let checkbox = if offers_session_continue(prompt) {
        Some(strings.update_continue_sessions)
    } else {
        None
    };
    let (response, checked) = host.show_native_dialog(message, &detail, &[strings.cancel, confirm_label], checkbox)?;
    Some((response == 1, sessions_to_continue(prompt, checked)))
}

pub fn confirm_quit_in_app(
    host: &mut dyn QuitConfirmHost,
    locale: QuitLocale,
    prompt: &QuitConfirmPrompt,
) -> Option<(bool, Vec<String>)> {
    let request_id = begin_quit_confirm(None, |_, _| {});
    match host.show_in_app_dialog(request_id, prompt) {
        Some((QuitConfirmChoice::Unavailable, _)) | None => {
            let _ = cancel_pending_quit_confirm();
            confirm_quit_native(host, locale, prompt)
        }
        Some((choice, continue_sessions)) => {
            let _ = resolve_quit_confirm_response(choice, Some(request_id), continue_sessions);
            Some((choice == QuitConfirmChoice::Quit, sessions_to_continue(prompt, continue_sessions)))
        }
    }
}

pub fn run_quit_confirmation(
    host: &mut dyn QuitConfirmHost,
    locale: QuitLocale,
    purpose: &str,
) -> Option<(bool, Vec<String>)> {
    let origin = host.embedded_server_origin()?;
    let token = host.desktop_server_secret();
    let (prompt, reasons) = query_quit_prompt_with_reasons(host, &origin, token.as_deref(), purpose);
    if reasons.is_empty() {
        return None;
    }
    track_quit_confirmation(host, "shown");
    let answer = if host.renderer_ready() && !host.renderer_unresponsive() {
        confirm_quit_in_app(host, locale, &prompt)
    } else {
        confirm_quit_native(host, locale, &prompt)
    };
    if let Some((quit, _)) = &answer {
        track_quit_confirmation(host, if *quit { "quit" } else { "cancel" });
    }
    answer
}

pub fn should_block_quit(host: &mut dyn QuitConfirmHost, locale: QuitLocale) -> bool {
    matches!(run_quit_confirmation(host, locale, "quit"), Some((false, _)))
}

pub fn should_block_relaunch(host: &mut dyn QuitConfirmHost, locale: QuitLocale) -> bool {
    matches!(run_quit_confirmation(host, locale, "restart"), Some((false, _)))
}

pub fn confirm_update_restart(host: &mut dyn QuitConfirmHost, locale: QuitLocale) -> (bool, Vec<String>) {
    match run_quit_confirmation(host, locale, "update") {
        None => (true, Vec::new()),
        Some((quit, ids)) => (quit, if quit { ids } else { Vec::new() }),
    }
}

/// `enqueueQuitConfirm(task)`: serializes quit-confirmation tasks on a single
/// chain so overlapping close/quit/update requests never run concurrently.
pub fn enqueue_quit_confirm<T>(task: impl FnOnce() -> T) -> T {
    static QUIT_CONFIRM_CHAIN: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();
    let _guard = QUIT_CONFIRM_CHAIN
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    task()
}
