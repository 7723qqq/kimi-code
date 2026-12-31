//! Ported from apps/desktop/src/main/server/session-continue.ts (138 lines).
//! The pending-continue store is injected so the arm/skip/continue decision
//! table is testable without the UI state file.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SESSION_CONTINUE_TTL_MS: i64 = 10 * 60 * 1_000;
pub const BUSY_SESSIONS_PAGE_SIZE: usize = 100;
pub const BUSY_SESSIONS_PAGE_LIMIT: usize = 10;
pub const CONTINUE_TIMEOUT_MS: u64 = 15_000;
pub const SESSION_TITLE_MAX_LENGTH: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusySession {
    pub id: String,
    pub title: String,
    pub turn_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSessionContinue {
    pub session_ids: Vec<String>,
    pub armed_at: i64,
    pub from_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContinueOutcome {
    /// Nothing was armed, or the list was empty.
    None,
    /// The update was not applied (same version).
    NotUpdated,
    /// The restart happened too long after arming.
    Expired,
    /// Every session was posted to.
    Attempted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContinueResult {
    pub outcome: ContinueOutcome,
    pub session_count: usize,
    pub continued_count: usize,
}

/// session-continue.ts: sessionDisplayTitle — the first non-blank of
/// title/last_prompt, whitespace-collapsed, truncated to 60 chars with `…`.
pub fn session_display_title(id: &str, title: Option<&str>, last_prompt: Option<&str>) -> String {
    let text = [title, last_prompt]
        .into_iter()
        .flatten()
        .find(|value| !value.trim().is_empty())
        .map(|value| value.to_string())
        .unwrap_or_else(|| id.chars().take(12).collect::<String>());
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() > SESSION_TITLE_MAX_LENGTH {
        let mut out: String = chars[..SESSION_TITLE_MAX_LENGTH - 1].iter().collect();
        out.push('…');
        out
    } else {
        collapsed
    }
}

/// session-continue.ts: busySessionFrom
pub fn busy_session_from(item: &Value) -> Option<BusySession> {
    let obj = item.as_object()?;
    let id = obj.get("id")?.as_str()?;
    if id.is_empty() {
        return None;
    }
    let title = session_display_title(
        id,
        obj.get("title").and_then(|v| v.as_str()),
        obj.get("last_prompt").and_then(|v| v.as_str()),
    );
    Some(BusySession { id: id.to_string(), title, turn_running: obj.get("activity").and_then(|v| v.as_str()) == Some("turn") })
}

/// session-continue.ts: pageData + the item projection of one page.
pub fn busy_sessions_from_page(payload: &Value) -> Vec<BusySession> {
    let data = payload.get("data").unwrap_or(&Value::Null);
    let Some(items) = data.get("items").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    items.iter().filter_map(busy_session_from).collect()
}

/// session-continue.ts: the `has_more` / `next_page_token` continuation.
pub fn next_page_token(payload: &Value) -> Option<String> {
    let data = payload.get("data")?;
    if data.get("has_more")?.as_bool()? != true {
        return None;
    }
    data.get("next_page_token")?.as_str().map(|s| s.to_string())
}

/// session-continue.ts: prepareSessionContinue — an empty list disarms.
pub fn prepare_session_continue(
    session_ids: &[String],
    now_ms: i64,
    version: &str,
    save: impl FnOnce(Option<PendingSessionContinue>),
    mut track: impl FnMut(&str, usize),
) -> Option<PendingSessionContinue> {
    if session_ids.is_empty() {
        save(None);
        return None;
    }
    let pending = PendingSessionContinue {
        session_ids: session_ids.to_vec(),
        armed_at: now_ms,
        from_version: version.to_string(),
    };
    save(Some(pending.clone()));
    track("armed", session_ids.len());
    Some(pending)
}

/// session-continue.ts: continueSessionsAfterRestart decision table. `post` is
/// the per-session continue call; it returns whether the session was continued.
pub fn continue_sessions_after_restart(
    pending: Option<PendingSessionContinue>,
    current_version: &str,
    now_ms: i64,
    mut post: impl FnMut(&str) -> bool,
    mut track: impl FnMut(ContinueOutcome, usize, usize),
) -> ContinueResult {
    let Some(pending) = pending.filter(|p| !p.session_ids.is_empty()) else {
        return ContinueResult { outcome: ContinueOutcome::None, session_count: 0, continued_count: 0 };
    };
    let session_count = pending.session_ids.len();
    if pending.from_version == current_version {
        track(ContinueOutcome::NotUpdated, session_count, 0);
        return ContinueResult { outcome: ContinueOutcome::NotUpdated, session_count, continued_count: 0 };
    }
    let age = now_ms - pending.armed_at;
    if age < 0 || age > SESSION_CONTINUE_TTL_MS {
        track(ContinueOutcome::Expired, session_count, 0);
        return ContinueResult { outcome: ContinueOutcome::Expired, session_count, continued_count: 0 };
    }
    let mut continued = 0;
    for session_id in &pending.session_ids {
        if post(session_id) {
            continued += 1;
        }
    }
    track(ContinueOutcome::Attempted, session_count, continued);
    ContinueResult { outcome: ContinueOutcome::Attempted, session_count, continued_count: continued }
}

pub fn session_continue_self_checks() -> Result<(), String> {
    if session_display_title("abcdefghijklmno", None, None) != "abcdefghijkl" {
        return Err("id fallback".into());
    }
    if session_display_title("id", Some("  "), Some(" prompt  text ")) != "prompt text" {
        return Err("last prompt".into());
    }
    let long = "x".repeat(80);
    let truncated = session_display_title("id", Some(&long), None);
    if truncated.chars().count() != SESSION_TITLE_MAX_LENGTH || !truncated.ends_with('…') {
        return Err(format!("truncation: {}", truncated.chars().count()));
    }
    let page = json!({"data": {"items": [
        {"id": "s1", "title": "One", "activity": "turn"},
        {"id": "", "title": "bad"},
        {"id": "s2", "last_prompt": "Two", "activity": "idle"}
    ], "has_more": true, "next_page_token": "tok"}});
    let sessions = busy_sessions_from_page(&page);
    if sessions.len() != 2
        || sessions[0].id != "s1"
        || sessions[0].title != "One"
        || !sessions[0].turn_running
        || sessions[1].title != "Two"
        || sessions[1].turn_running
    {
        return Err(format!("busy sessions: {sessions:?}"));
    }
    if next_page_token(&page).as_deref() != Some("tok") {
        return Err("page token".into());
    }
    if next_page_token(&json!({"data": {"items": [], "has_more": false, "next_page_token": "t"}})).is_some() {
        return Err("no more".into());
    }
    let mut saved = None;
    let armed = prepare_session_continue(&["a".into(), "b".into()], 1000, "1.0.0", |p| saved = p.clone(), |_, _| {});
    if armed.is_none() || saved.is_none() {
        return Err("armed".into());
    }
    let mut disarmed = true;
    prepare_session_continue(&[], 1000, "1.0.0", |p| disarmed = p.is_none(), |_, _| {});
    if !disarmed {
        return Err("empty disarms".into());
    }
    let pending = PendingSessionContinue { session_ids: vec!["a".into()], armed_at: 1000, from_version: "1.0.0".into() };
    let result = continue_sessions_after_restart(Some(pending.clone()), "1.0.0", 2000, |_| true, |_, _, _| {});
    if result.outcome != ContinueOutcome::NotUpdated {
        return Err("not updated".into());
    }
    let result = continue_sessions_after_restart(Some(pending.clone()), "1.0.1", 1000 + SESSION_CONTINUE_TTL_MS + 1, |_| true, |_, _, _| {});
    if result.outcome != ContinueOutcome::Expired {
        return Err("expired".into());
    }
    let result = continue_sessions_after_restart(Some(pending.clone()), "1.0.1", 1000 - 1, |_| true, |_, _, _| {});
    if result.outcome != ContinueOutcome::Expired {
        return Err("negative age".into());
    }
    let result = continue_sessions_after_restart(Some(pending.clone()), "1.0.1", 2000, |_| true, |_, _, _| {});
    if result.outcome != ContinueOutcome::Attempted || result.continued_count != 1 {
        return Err(format!("attempted: {result:?}"));
    }
    let result = continue_sessions_after_restart(Some(pending), "1.0.1", 2000, |_| false, |_, _, _| {});
    if result.continued_count != 0 {
        return Err("failure count".into());
    }
    if continue_sessions_after_restart(None, "1.0.1", 2000, |_| true, |_, _, _| {}).outcome != ContinueOutcome::None {
        return Err("nothing pending".into());
    }
    Ok(())
}

pub fn auth_headers(token: Option<&str>) -> Vec<(&'static str, String)> {
    match token.filter(|t| !t.is_empty()) {
        Some(t) => vec![("Authorization", format!("Bearer {t}"))],
        None => Vec::new(),
    }
}

pub fn busy_sessions_page_url(origin: &str, page_token: Option<&str>) -> String {
    let base = format!(
        "{}/api/v1/sessions?busy=true&archived=all&page_size={BUSY_SESSIONS_PAGE_SIZE}",
        origin.trim_end_matches('/')
    );
    match page_token.filter(|t| !t.is_empty()) {
        Some(t) => format!("{base}&page_token={}", url_escape_segment(t)),
        None => base,
    }
}

pub fn page_data(payload: &Value) -> &Value {
    payload.get("data").unwrap_or(&Value::Null)
}

pub fn error_message(error: &str) -> String {
    error.to_string()
}

pub fn continue_session(origin: &str, session_id: &str, token: Option<&str>) -> (String, Vec<(&'static str, String)>) {
    let url = format!(
        "{}/api/v1/sessions/{}:continue",
        origin.trim_end_matches('/'),
        url_escape_segment(session_id)
    );
    let mut headers = auth_headers(token);
    headers.push(("Content-Type", "application/json".to_string()));
    (url, headers)
}

pub fn list_busy_sessions(
    origin: &str,
    token: Option<&str>,
    mut fetch_page: impl FnMut(&str, &[(&'static str, String)]) -> Result<Value, String>,
) -> Result<Vec<BusySession>, String> {
    let headers = auth_headers(token);
    let mut sessions = Vec::new();
    let mut token_opt: Option<String> = None;
    for _ in 0..BUSY_SESSIONS_PAGE_LIMIT {
        let url = busy_sessions_page_url(origin, token_opt.as_deref());
        let payload = fetch_page(&url, &headers)?;
        sessions.extend(busy_sessions_from_page(&payload));
        token_opt = next_page_token(&payload);
        if token_opt.is_none() {
            break;
        }
    }
    Ok(sessions)
}
