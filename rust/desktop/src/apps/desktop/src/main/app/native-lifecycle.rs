use super::quit_confirm::{self, QuitConfirmHost, QuitConfirmPrompt, QuitLocale};
use crate::packages::app_core::src::api::daemon::http::{Http, HttpCancellation};
use crate::prelude::*;
use gpui_kit::*;
use std::collections::VecDeque;
use std::sync::{atomic::{AtomicBool, Ordering}, mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose { Quit, Restart, Update, CheckRestart }
impl Purpose { fn tag(self) -> &'static str { match self { Self::Quit => "quit", Self::Update => "update", _ => "restart" } } }
type Decision = Arc<Mutex<Option<mpsc::SyncSender<bool>>>>;
fn cancel_decision(cancelled: &AtomicBool, reply: &Decision) {
    cancelled.store(true, Ordering::Release);
    if let Some(reply) = reply.lock().unwrap_or_else(|error| error.into_inner()).take() { let _ = reply.try_send(false); }
}
struct Request { purpose: Purpose, cancelled: Arc<AtomicBool>, reply: Option<Decision> }
impl Drop for Request {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(reply) = &self.reply { cancel_decision(&self.cancelled, reply); }
    }
}
fn decisions() -> &'static Mutex<Vec<(Arc<AtomicBool>, Decision)>> { static STATE: OnceLock<Mutex<Vec<(Arc<AtomicBool>, Decision)>>> = OnceLock::new(); STATE.get_or_init(Default::default) }
struct Worker { cancelled: Arc<AtomicBool>, cancellation: Option<HttpCancellation>, thread: std::thread::JoinHandle<()> }
static READY: AtomicBool = AtomicBool::new(false);
static APPROVED: AtomicBool = AtomicBool::new(false);
fn requests() -> &'static Mutex<VecDeque<Request>> { static STATE: OnceLock<Mutex<VecDeque<Request>>> = OnceLock::new(); STATE.get_or_init(Default::default) }
fn active_request() -> &'static Mutex<Option<(Purpose, std::sync::Weak<AtomicBool>)>> { static STATE: OnceLock<Mutex<Option<(Purpose, std::sync::Weak<AtomicBool>)>>> = OnceLock::new(); STATE.get_or_init(Default::default) }
fn workers() -> &'static Mutex<Vec<Worker>> { static STATE: OnceLock<Mutex<Vec<Worker>>> = OnceLock::new(); STATE.get_or_init(Default::default) }
fn enqueue(request: Request) -> bool {
    if !READY.load(Ordering::Acquire) { return false; }
    let mut queue = requests().lock().unwrap_or_else(|error| error.into_inner());
    if queue.len() >= 8 { return false; }
    if request.reply.is_none() {
        if queue.iter().any(|pending| pending.purpose == request.purpose) { return false; }
        if active_request().lock().unwrap_or_else(|error| error.into_inner()).as_ref().is_some_and(|(purpose, signal)| *purpose == request.purpose && signal.upgrade().is_some_and(|signal| !signal.load(Ordering::Acquire))) { return false; }
    }
    queue.push_back(request); true
}
pub fn request_quit() -> bool { enqueue(Request { purpose: Purpose::Quit, cancelled: Arc::new(AtomicBool::new(false)), reply: None }) }
pub fn request_restart() -> bool { enqueue(Request { purpose: Purpose::Restart, cancelled: Arc::new(AtomicBool::new(false)), reply: None }) }
pub fn request_update() -> bool { enqueue(Request { purpose: Purpose::Update, cancelled: Arc::new(AtomicBool::new(false)), reply: None }) }
pub fn confirm_relaunch_blocking() -> bool {
    if !READY.load(Ordering::Acquire) { return false; }
    let (reply, answer) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let reply = Arc::new(Mutex::new(Some(reply)));
    {
        let mut pending = decisions().lock().unwrap_or_else(|error| error.into_inner());
        if pending.len() >= 8 { return true; }
        pending.push((cancelled.clone(), reply.clone()));
    }
    let queued = enqueue(Request { purpose: Purpose::CheckRestart, cancelled: cancelled.clone(), reply: Some(reply) });
    let confirmed = queued && answer.recv().unwrap_or(false);
    decisions().lock().unwrap_or_else(|error| error.into_inner()).retain(|(signal, _)| !Arc::ptr_eq(signal, &cancelled));
    !confirmed
}

struct QueryHost { http: Http, client: reqwest::blocking::Client, cancelled: Arc<AtomicBool>, busy_checked: bool, remote_checked: bool }
impl QueryHost {
    fn get(&self, url: &str) -> Result<Value, String> { self.get_with_timeout(url, Duration::from_millis(quit_confirm::BUSY_SESSIONS_QUERY_TIMEOUT_MS)) }
    fn get_with_timeout(&self, url: &str, timeout: Duration) -> Result<Value, String> {
        use std::io::Read;
        if self.cancelled.load(Ordering::Acquire) { return Err("Native quit query cancelled".into()); }
        let parsed = url::Url::parse(url).map_err(|error| error.to_string())?;
        let origin = url::Url::parse(&format!("http://{}/", self.http.addr)).map_err(|error| error.to_string())?;
        if parsed.origin() != origin.origin() { return Err("Native quit query must use the active daemon".into()); }
        let mut request = self.client.get(parsed).timeout(timeout).header("X-Kimi-Client-Version", super::identity::native_desktop_version());
        let token = self.http.token();
        if !token.is_empty() { request = request.bearer_auth(token); }
        let response = request.send().and_then(reqwest::blocking::Response::error_for_status).map_err(|error| error.without_url().to_string())?;
        let mut bytes = Vec::new();
        response.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        if bytes.len() > 4 * 1024 * 1024 { return Err("Native quit response exceeds limit".into()); }
        let value: Value = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if value["code"].as_i64().is_some_and(|code| code != 0) { return Err("Native quit daemon request failed".into()); }
        Ok(value)
    }
}
impl QuitConfirmHost for QueryHost {
    fn request_json(&mut self, url: &str, _: Option<&str>) -> Result<Value, String> {
        let value = self.get(url)?;
        if url.contains("/api/v1/sessions?") { self.busy_checked = value["data"]["items"].is_array(); }
        if url.ends_with("/api/v1/remote-control") { self.remote_checked = quit_confirm::parse_remote_control_enabled(&value).is_some(); }
        Ok(value)
    }
    fn list_busy_sessions(&mut self, origin: &str, _: Option<&str>) -> Result<Vec<(String, String, bool)>, String> {
        use crate::server::session_continue::{busy_sessions_from_page, next_page_token, BUSY_SESSIONS_PAGE_LIMIT, BUSY_SESSIONS_PAGE_SIZE};
        let mut result = Vec::new();
        let mut token: Option<String> = None;
        let deadline = std::time::Instant::now() + Duration::from_millis(quit_confirm::BUSY_SESSIONS_QUERY_TIMEOUT_MS);
        for _ in 0..BUSY_SESSIONS_PAGE_LIMIT {
            let mut url = url::Url::parse(&format!("{}/api/v1/sessions", origin.trim_end_matches('/'))).map_err(|error| error.to_string())?;
            url.query_pairs_mut().append_pair("busy", "true").append_pair("archived", "all").append_pair("page_size", &BUSY_SESSIONS_PAGE_SIZE.to_string());
            if let Some(token) = &token { url.query_pairs_mut().append_pair("page_token", token); }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() { return Err("Native busy session pagination timed out".into()); }
            let payload = self.get_with_timeout(url.as_str(), remaining)?;
            result.extend(busy_sessions_from_page(&payload).into_iter().map(|session| (session.id, session.title, session.turn_running)));
            match next_page_token(&payload) { Some(next) if token.as_ref() != Some(&next) => token = Some(next), _ => return Ok(result) }
        }
        Ok(result)
    }
    fn embedded_server_origin(&self) -> Option<String> { Some(format!("http://{}", self.http.addr)) }
    fn desktop_server_secret(&self) -> Option<String> { Some(self.http.token()) }
    fn set_remote_control_previous_enabled(&mut self, enabled: bool) { super::ui_state::set_remote_control_previous_enabled(enabled, &super::ui_state::default_ui_state_file()); }
    fn track_event(&mut self, action: &str) { crate::diagnostics::track::track_desktop_event("quit_confirmation", json!({"action":action})); }
    fn log_warn(&mut self, message: &str) { crate::diagnostics::log::warn(message); }
}

fn query(http: Option<Http>, purpose: Purpose, fallback: QuitConfirmPrompt, fallback_busy: bool, cancelled: Arc<AtomicBool>) -> (QuitConfirmPrompt, Vec<String>) {
    let mut reasons = Vec::new();
    if fallback_busy { reasons.push("busy".into()); }
    if fallback.remote_control { reasons.push("remote-control".into()); }
    let Some(http) = http else { return (fallback, reasons); };
    let client = match reqwest::blocking::Client::builder().timeout(Duration::from_millis(quit_confirm::BUSY_SESSIONS_QUERY_TIMEOUT_MS)).redirect(reqwest::redirect::Policy::none()).build() {
        Ok(client) => client,
        Err(error) => { crate::diagnostics::log::warn(&format!("Native quit query setup failed: {error}")); return (fallback, reasons); },
    };
    let origin = format!("http://{}", http.addr);
    let mut host = QueryHost { http, client, cancelled, busy_checked: false, remote_checked: false };
    let (mut prompt, mut queried) = quit_confirm::query_quit_prompt_with_reasons(&mut host, &origin, None, purpose.tag());
    if !host.busy_checked && fallback_busy && !queried.iter().any(|reason| reason == "busy") { queried.push("busy".into()); }
    if !host.remote_checked && fallback.remote_control { prompt.remote_control = true; if !queried.iter().any(|reason| reason == "remote-control") { queried.push("remote-control".into()); } }
    if purpose != Purpose::Quit && !host.busy_checked && prompt.running_session_ids.is_empty() { prompt.running_session_ids = fallback.running_session_ids; prompt.session_titles = fallback.session_titles; }
    (prompt, queried)
}

fn start_query(request: &Request, http: Option<Http>, fallback: QuitConfirmPrompt, busy: bool) -> Result<mpsc::Receiver<(QuitConfirmPrompt, Vec<String>)>, String> {
    let mut workers = workers().lock().unwrap_or_else(|error| error.into_inner());
    let old = std::mem::take(&mut *workers);
    for worker in old { if worker.thread.is_finished() { if worker.thread.join().is_err() { crate::diagnostics::log::warn("Native quit query worker panicked"); } } else { workers.push(worker); } }
    let (sender, receiver) = mpsc::sync_channel(1);
    let cancelled = request.cancelled.clone();
    let cancel = cancelled.clone();
    let purpose = request.purpose;
    let thread = std::thread::Builder::new().name("desktop-quit-query".into()).spawn(move || { let result = query(http, purpose, fallback, busy, cancel); let _ = sender.send(result); }).map_err(|error| error.to_string())?;
    workers.push(Worker { cancelled, cancellation: None, thread });
    Ok(receiver)
}

pub fn cancel_pending() {
    READY.store(false, Ordering::Release);
    requests().lock().unwrap_or_else(|error| error.into_inner()).clear();
    if let Some((_, signal)) = active_request().lock().unwrap_or_else(|error| error.into_inner()).take() { if let Some(signal) = signal.upgrade() { signal.store(true, Ordering::Release); } }
    for (cancelled, reply) in decisions().lock().unwrap_or_else(|error| error.into_inner()).drain(..) { cancel_decision(&cancelled, &reply); }
    for worker in workers().lock().unwrap_or_else(|error| error.into_inner()).iter() { worker.cancelled.store(true, Ordering::Release); if let Some(cancellation) = &worker.cancellation { cancellation.cancel(); } }
}

pub fn shutdown() -> Result<(), String> {
    cancel_pending();
    let mut failed = false;
    for worker in std::mem::take(&mut *workers().lock().unwrap_or_else(|error| error.into_inner())) { failed |= worker.thread.join().is_err(); }
    if failed { Err("Native lifecycle worker panicked during shutdown".into()) } else { Ok(()) }
}

fn continue_after_update(http: &Http, pending: Option<crate::server::session_continue::PendingSessionContinue>, current: &str, cancelled: &AtomicBool, cancellation: &HttpCancellation) -> crate::server::session_continue::ContinueResult {
    use crate::server::session_continue::{continue_sessions_after_restart, ContinueOutcome, CONTINUE_TIMEOUT_MS};
    continue_sessions_after_restart(pending, current, crate::diagnostics::track::telemetry_now_ms(), |id| {
        if cancelled.load(Ordering::Acquire) { return false; }
        let path = format!("/api/v1/sessions/{}:continue", crate::pathEncoding::url_escape_segment(id));
        match http.request_timeout_cancellable("POST", &path, Some(json!({})), CONTINUE_TIMEOUT_MS / 1000, cancellation) {
            Ok(_) => true,
            Err(error) => { crate::diagnostics::log::warn(&format!("[kimi-desktop] session {id} was not continued after the update restart: {error}")); false },
        }
    }, |outcome, session_count, continued_count| {
        let outcome = match outcome { ContinueOutcome::None => "none", ContinueOutcome::NotUpdated => "not_updated", ContinueOutcome::Expired => "expired", ContinueOutcome::Attempted => "attempted" };
        crate::diagnostics::track::track_desktop_event("update_session_continue", json!({"outcome":outcome,"session_count":session_count,"continued_count":continued_count}));
    })
}

fn start_session_continue(http: Http) {
    let Some(pending) = super::ui_state::take_pending_session_continue(&super::ui_state::default_ui_state_file()) else { return; };
    if !(0.0..=i64::MAX as f64).contains(&pending.armed_at) { return; }
    let pending = crate::server::session_continue::PendingSessionContinue { session_ids: pending.session_ids, armed_at: pending.armed_at as i64, from_version: pending.from_version };
    let cancelled = Arc::new(AtomicBool::new(false));
    let cancellation = HttpCancellation::default();
    let cancel = cancelled.clone();
    let signal = cancellation.clone();
    let version = crate::release::pr_preview_launcher::host_identity().0;
    let thread = std::thread::Builder::new().name("desktop-update-session-continue".into()).spawn(move || { continue_after_update(&http, Some(pending), &version, &cancel, &signal); });
    match thread {
        Ok(thread) => workers().lock().unwrap_or_else(|error| error.into_inner()).push(Worker { cancelled, cancellation: Some(cancellation), thread }),
        Err(error) => crate::diagnostics::log::warn(&format!("Could not start session continuation after update: {error}")),
    }
}

pub fn attach(desktop: &Entity<Desktop>, window: &mut Window, cx: &mut App) {
    cx.on_app_quit(|_| { cancel_pending(); std::future::ready(()) }).detach();
    let handle = window.window_handle();
    let bounds = handle;
    window.on_window_should_close(cx, move |window, cx| {
        crate::window::save_window_bounds(window.bounds());
        if APPROVED.load(Ordering::Acquire) || crate::release::pr_preview_launcher::shutdown_requested() { return true; }
        #[cfg(windows)]
        if crate::shell::tray::tray_hide_on_close() { crate::shell::tray::tray_hide_main_window(); return false; }
        #[cfg(target_os = "macos")]
        { cx.hide(); return false; }
        #[cfg(not(target_os = "macos"))]
        { if !crate::window::window_registry::should_intercept_main_window_close() { request_quit(); } false }
    });
    let desktop = desktop.downgrade();
    READY.store(true, Ordering::Release);
    APPROVED.store(false, Ordering::Release);
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut continued = false;
        loop {
            cx.background_executor().timer(Duration::from_millis(30)).await;
            if desktop.update(cx, |_, _| ()).is_err() { break; }
            if !continued { if let Ok(http) = crate::renderer::lib::daemonConnection::desktop_daemon_http() { continued = true; start_session_continue(http); } }
            let request = {
                let mut queue = requests().lock().unwrap_or_else(|error| error.into_inner());
                let request = queue.pop_front();
                if let Some(request) = &request { *active_request().lock().unwrap_or_else(|error| error.into_inner()) = Some((request.purpose, Arc::downgrade(&request.cancelled))); }
                request
            };
            let Some(request) = request else { continue; };
            if request.cancelled.load(Ordering::Acquire) { continue; }
            let snapshot = desktop.update(cx, |desktop, _| {
                let sessions = desktop.sessions.iter().filter(|session| session.activity == "turn").collect::<Vec<_>>();
                (QuitConfirmPrompt { purpose: request.purpose.tag().into(), session_titles: sessions.iter().map(|session| session.title.clone()).collect(), running_session_ids: sessions.iter().map(|session| session.id.clone()).collect(), remote_control: desktop.last_remote_enabled }, desktop.is_running || desktop.sessions.iter().any(|session| session.busy), desktop.quit_dont_ask, QuitLocale::from_tag(desktop.locale().as_str()))
            });
            let Ok((fallback, busy, skip, locale)) = snapshot else { break; };
            let http = crate::renderer::lib::daemonConnection::desktop_daemon_http().ok();
            let query = match start_query(&request, http, fallback.clone(), busy) { Ok(query) => query, Err(error) => { crate::diagnostics::log::warn(&error); super::native_dialog::warning(quit_confirm::quit_confirm_strings(locale).title, &error); continue; } };
            let (prompt, reasons) = loop {
                match query.try_recv() {
                    Ok(value) => break value,
                    Err(mpsc::TryRecvError::Disconnected) => break (fallback.clone(), vec!["busy".into()]),
                    Err(mpsc::TryRecvError::Empty) => cx.background_executor().timer(Duration::from_millis(20)).await,
                }
                if request.cancelled.load(Ordering::Acquire) { break (fallback.clone(), Vec::new()); }
            };
            if request.cancelled.load(Ordering::Acquire) { continue; }
            let mut confirmed = reasons.is_empty() || request.purpose == Purpose::Quit && skip;
            let mut ids = Vec::new();
            if !confirmed {
                crate::diagnostics::track::track_desktop_event("quit_confirmation", json!({"action":"shown","purpose":request.purpose.tag()}));
                let answer = cx.update(|cx| crate::window::native_quit_window::show(prompt.clone(), &reasons, locale, request.cancelled.clone(), cx));
                loop {
                    match answer.try_recv() {
                        Ok(answer) => { confirmed = answer.confirmed; ids = quit_confirm::sessions_to_continue(&prompt, answer.continue_sessions); break; },
                        Err(mpsc::TryRecvError::Disconnected) => break,
                        Err(mpsc::TryRecvError::Empty) => cx.background_executor().timer(Duration::from_millis(20)).await,
                    }
                    if request.cancelled.load(Ordering::Acquire) || desktop.update(cx, |_, _| ()).is_err() { break; }
                }
                crate::diagnostics::track::track_desktop_event("quit_confirmation", json!({"action":if confirmed {"quit"} else {"cancel"},"purpose":request.purpose.tag()}));
            }
            if request.cancelled.load(Ordering::Acquire) { confirmed = false; }
            if let Some(reply) = &request.reply { if let Some(reply) = reply.lock().unwrap_or_else(|error| error.into_inner()).take() { let _ = reply.try_send(confirmed); } continue; }
            if !confirmed { cx.update(|_| crate::window::window_registry::cancel_quitting()); continue; }
            if request.purpose == Purpose::Restart {
                if let Err(error) = crate::release::pr_preview_launcher::request_restart() { crate::diagnostics::log::warn(&error); }
                continue;
            }
            if request.purpose == Purpose::Update {
                let pending = if ids.is_empty() { None } else { Some(super::ui_state::PendingSessionContinue { session_ids: ids, armed_at: crate::diagnostics::track::telemetry_now_ms() as f64, from_version: crate::release::pr_preview_launcher::host_identity().0 }) };
                if let Err(error) = super::ui_state::save_pending_session_continue(pending.as_ref(), &super::ui_state::default_ui_state_file()) { crate::diagnostics::log::warn(&error.to_string()); continue; }
                if let Some(pending) = &pending { crate::diagnostics::track::track_desktop_event("update_session_continue", json!({"outcome":"armed","session_count":pending.session_ids.len()})); }
                if let Err(error) = crate::release::updater::schedule_native_update_install() {
                    if let Err(error) = super::ui_state::save_pending_session_continue(None, &super::ui_state::default_ui_state_file()) { crate::diagnostics::log::warn(&format!("Could not clear failed update continuation: {error}")); }
                    crate::diagnostics::log::warn(&error);
                    super::native_dialog::warning(quit_confirm::quit_confirm_strings(locale).update_title, &error);
                    continue;
                }
            }
            APPROVED.store(true, Ordering::Release);
            let _ = bounds.update(cx, |_, window, _| crate::window::save_window_bounds(window.bounds()));
            let _ = desktop.update(cx, |desktop, cx| { desktop.capture_panel_snapshot(); crate::window::window_registry::mark_quitting(); cx.quit(); });
        }
        READY.store(false, Ordering::Release);
    }).detach();
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[core::prelude::v1::test]
    fn native_relaunch_cancellation_answers_once_and_releases_the_waiter() {
        let cancelled = AtomicBool::new(false);
        let (reply, answer) = mpsc::sync_channel(1);
        let decision = Arc::new(Mutex::new(Some(reply)));
        cancel_decision(&cancelled, &decision);
        cancel_decision(&cancelled, &decision);
        assert!(cancelled.load(Ordering::Acquire));
        assert_eq!(answer.try_recv(), Ok(false));
        assert_eq!(answer.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert!(decision.lock().unwrap().is_none());
    }

    #[core::prelude::v1::test]
    fn native_relaunch_dropped_request_cancels_the_pending_confirmation() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (reply, answer) = mpsc::sync_channel(1);
        let decision = Arc::new(Mutex::new(Some(reply)));
        let request = Request { purpose: Purpose::CheckRestart, cancelled: cancelled.clone(), reply: Some(decision.clone()) };
        drop(request);
        assert!(cancelled.load(Ordering::Acquire));
        assert_eq!(answer.try_recv(), Ok(false));
        assert!(decision.lock().unwrap().is_none());
    }

    fn http(addr: String) -> Http {
        Http { addr, token: Arc::new(Mutex::new("fixture-token".into())), token_from_file: false, host_router: Default::default(), session_hosts: Default::default(), ws_hosts: Default::default() }
    }
    fn host(http: Http, cancelled: bool) -> QueryHost {
        QueryHost { http, client: reqwest::blocking::Client::builder().timeout(Duration::from_millis(quit_confirm::BUSY_SESSIONS_QUERY_TIMEOUT_MS)).redirect(reqwest::redirect::Policy::none()).build().unwrap(), cancelled: Arc::new(AtomicBool::new(cancelled)), busy_checked: false, remote_checked: false }
    }
    fn server(responses: Vec<Value>) -> (Http, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let http = http(listener.local_addr().unwrap().to_string());
        listener.set_nonblocking(true).unwrap();
        let thread = std::thread::spawn(move || responses.into_iter().map(|response| {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            let (mut socket, _) = loop {
                match listener.accept() {
                    Ok(socket) => break socket,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => { assert!(std::time::Instant::now() < deadline, "Native quit query did not reach the fixture daemon"); std::thread::park_timeout(Duration::from_millis(5)); },
                    Err(error) => panic!("Native quit query fixture accept failed: {error}"),
                }
            };
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") { let mut byte = [0]; socket.read_exact(&mut byte).unwrap(); request.push(byte[0]); assert!(request.len() <= 8192); }
            let body = response.to_string();
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
            String::from_utf8(request).unwrap()
        }).collect());
        (http, thread)
    }

    #[core::prelude::v1::test]
    fn native_quit_queries_the_authenticated_active_daemon_and_rejects_other_origins() {
        let (http, server) = server(vec![json!({"code":0,"data":{"items":[{"id":"another-session"}]}})]);
        let origin = format!("http://{}", http.addr);
        let mut host = host(http, false);
        assert!(host.get("http://127.0.0.1:1/api/v1/sessions").is_err());
        assert!(quit_confirm::has_busy_session(&host.request_json(&quit_confirm::busy_sessions_url(&origin), None).unwrap()));
        assert!(host.busy_checked);
        let requests = server.join().unwrap();
        assert!(requests[0].to_ascii_lowercase().contains("authorization: bearer fixture-token"));
        assert!(requests[0].contains("archived=all"));
    }

    #[core::prelude::v1::test]
    fn native_update_confirmation_reads_all_busy_pages_and_continues_only_running_turns() {
        let (http, server) = server(vec![
            json!({"code":0,"data":{"items":[{"id":"remote-turn","title":"Remote session","activity":"turn"}],"has_more":true,"next_page_token":"next+ page"}}),
            json!({"code":0,"data":{"items":[{"id":"archived-approval","title":"Archived session","activity":"approval"}],"has_more":false}}),
        ]);
        let origin = format!("http://{}", http.addr);
        let sessions = host(http, false).list_busy_sessions(&origin, None).unwrap();
        assert_eq!(sessions, vec![("remote-turn".into(), "Remote session".into(), true), ("archived-approval".into(), "Archived session".into(), false)]);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].contains("page_token=next%2B+page"));
        assert!(requests.iter().all(|request| request.contains("archived=all")));
    }

    #[core::prelude::v1::test]
    fn native_update_continuation_uses_the_real_authenticated_continue_route() {
        let (http, server) = server(vec![json!({"code":0,"data":{}})]);
        let pending = crate::server::session_continue::PendingSessionContinue { session_ids: vec!["remote/session ?".into()], armed_at: crate::diagnostics::track::telemetry_now_ms(), from_version: "1.8.1".into() };
        let result = continue_after_update(&http, Some(pending), "1.8.2", &AtomicBool::new(false), &HttpCancellation::default());
        assert_eq!(result.continued_count, 1);
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/v1/sessions/remote%2Fsession%20%3F:continue "));
        assert!(requests[0].to_ascii_lowercase().contains("authorization: bearer fixture-token"));
    }

    #[core::prelude::v1::test]
    fn native_quit_query_cancels_before_network_and_preserves_disconnected_busy_state() {
        assert!(host(http("127.0.0.1:1".into()), true).get("http://127.0.0.1:1/api/v1/sessions").unwrap_err().contains("cancelled"));
        let fallback = QuitConfirmPrompt { purpose: "quit".into(), session_titles: vec![], running_session_ids: vec![], remote_control: true };
        let (prompt, reasons) = query(None, Purpose::Quit, fallback, true, Arc::new(AtomicBool::new(false)));
        assert!(prompt.remote_control);
        assert_eq!(reasons, vec!["busy", "remote-control"]);
    }
}
