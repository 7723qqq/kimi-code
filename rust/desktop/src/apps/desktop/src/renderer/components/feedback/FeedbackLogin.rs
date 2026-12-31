use crate::prelude::*;
use crate::apps::desktop::src::renderer::lib::feedbackReceipt::CancelFlag;
use crate::packages::app_core::src::api::daemon::http::Http;
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, OnceLock};

#[derive(Clone)]
struct LoginTarget { identity: usize, host: Option<String>, generation: u64, owner: Option<EntityId> }
#[derive(Default)]
struct LoginRequests {
    queue: VecDeque<LoginTarget>,
    claimed: BTreeMap<(usize, Option<String>), u64>,
    completed: BTreeMap<(usize, Option<String>), u64>,
}
fn requests() -> &'static Mutex<LoginRequests> {
    static REQUESTS: OnceLock<Mutex<LoginRequests>> = OnceLock::new();
    REQUESTS.get_or_init(Default::default)
}
thread_local! { static ACTIVE: std::cell::RefCell<Option<LoginTarget>> = const { std::cell::RefCell::new(None) }; }
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn request_login(http: &Http, host: Option<&str>) {
    let identity = std::sync::Arc::as_ptr(&http.token) as usize;
    let mut requests = requests().lock().unwrap_or_else(|error| error.into_inner());
    let key = (identity, host.map(str::to_string));
    if requests.claimed.contains_key(&key) { return; }
    if requests.queue.len() >= 16 {
        if let Some(removed) = requests.queue.pop_front() { requests.claimed.remove(&(removed.identity, removed.host)); }
    }
    let generation = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    requests.claimed.insert(key.clone(), generation);
    requests.queue.push_back(LoginTarget { identity, host: key.1, generation, owner: None });
}

pub(crate) fn clear_requests(http: &Http) {
    let identity = std::sync::Arc::as_ptr(&http.token) as usize;
    let mut requests = requests().lock().unwrap_or_else(|error| error.into_inner());
    requests.queue.retain(|request| request.identity != identity);
    requests.claimed.retain(|(owner, _), _| *owner != identity);
    requests.completed.retain(|(owner, _), _| *owner != identity);
}

pub(crate) fn completed_generation(http: &Http, host: Option<&str>) -> u64 {
    let identity = std::sync::Arc::as_ptr(&http.token) as usize;
    requests().lock().unwrap_or_else(|error| error.into_inner()).completed.get(&(identity, host.map(str::to_string))).copied().unwrap_or(0)
}

struct LoginView {
    owner: WeakEntity<Desktop>,
    target: LoginTarget,
    http: Http,
    cancel: CancelFlag,
    task: Option<Task<()>>,
    flow: Value,
    error: Option<String>,
    started: std::time::Instant,
    locale: Locale,
    closed: bool,
}

fn release_login_target(target: &LoginTarget) {
    let mut state = requests().lock().unwrap_or_else(|error| error.into_inner());
    let key = (target.identity, target.host.clone());
    if state.claimed.get(&key) == Some(&target.generation) { state.claimed.remove(&key); }
}

impl Drop for LoginView {
    fn drop(&mut self) {
        self.cancel.abort();
        if !self.closed && matches!(self.flow["status"].as_str(), Some("pending" | "starting")) {
            let http = self.http.clone();
            let path = self.path();
            let target = self.target.clone();
            if let Err(error) = std::thread::Builder::new().name("feedback-login-cancel".into()).spawn(move || {
                if let Err(error) = http.request_timeout("DELETE", &path, None, 5) { crate::diagnostics::log::warn(&format!("Feedback login cancellation failed: {error}")); }
                release_login_target(&target);
            }) { crate::diagnostics::log::warn(&format!("Feedback login cancellation could not start: {error}")); release_login_target(&self.target); }
        } else { release_login_target(&self.target); }
        ACTIVE.with_borrow_mut(|target| { if target.as_ref().is_some_and(|target| target.generation == self.target.generation) { target.take(); } });
    }
}

impl LoginView {
    fn path(&self) -> String { login_path(self.target.host.as_deref()) }

    fn new(owner: WeakEntity<Desktop>, target: LoginTarget, http: Http, locale: Locale, cx: &mut Context<Self>) -> Self {
        let mut view = Self { owner, target, http, cancel: CancelFlag::new(), task: None, flow: json!({"status":"starting"}), error: None, started: std::time::Instant::now(), locale, closed: false };
        view.start(cx);
        view
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.cancel.abort(); self.cancel = CancelFlag::new();
        self.flow = json!({"status":"starting"}); self.error = None;
        let http = self.http.clone(); let path = self.path(); let cancel = self.cancel.clone();
        let work = cx.background_executor().spawn(async move { http.request_timeout_cancellable("POST", &path, Some(json!({})), 40, cancel.cancellation()) });
        self.task = Some(cx.spawn(async move |weak, cx| {
            let result = work.await;
            if weak.update(cx, |this, cx| {
                match result { Ok(flow) => { this.flow = flow; this.started = std::time::Instant::now(); if this.flow["status"].as_str() == Some("authenticated") { this.finish(cx); } }, Err(error) => this.error = Some(error) }
                cx.notify();
            }).is_err() { return; }
            loop {
                let state = weak.update(cx, |this, _| {
                    if this.cancel.is_aborted() || this.error.is_some() || this.flow["status"].as_str() != Some("pending") { return None; }
                    Some((this.http.clone(), this.path(), this.cancel.clone(), this.flow["interval"].as_u64().unwrap_or(5).clamp(1, 60)))
                }).ok().flatten();
                let Some((http, path, cancel, interval)) = state else { break; };
                cx.background_executor().timer(Duration::from_secs(interval)).await;
                if cancel.is_aborted() { break; }
                let response = cx.background_executor().spawn(async move { http.request_timeout_cancellable("GET", &path, None, 40, cancel.cancellation()) }).await;
                if weak.update(cx, |this, cx| {
                    match response {
                        Ok(flow) => { if flow["status"].as_str() == Some("authenticated") { this.finish(cx); } else { this.flow = flow; } }
                        Err(error) => this.error = Some(error),
                    }
                    cx.notify();
                }).is_err() { break; }
            }
        }));
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.closed = true;
        self.flow = json!({"status":"authenticated"});
        {
            let mut requests = requests().lock().unwrap_or_else(|error| error.into_inner());
            requests.claimed.remove(&(self.target.identity, self.target.host.clone()));
        }
        {
            let mut requests = requests().lock().unwrap_or_else(|error| error.into_inner());
            if requests.completed.len() >= 64 {
                let oldest = requests.completed.iter().min_by_key(|(_, generation)| **generation).map(|(key, _)| key.clone());
                if let Some(key) = oldest { requests.completed.remove(&key); }
            }
            requests.completed.insert((self.target.identity, self.target.host.clone()), self.target.generation);
        }
        let _ = self.owner.update(cx, |owner, _| { let _ = owner.cmd_tx.send(UiCmd::FetchUserInfo); });
        let host = self.target.host.clone(); let http = self.http.clone();
        std::thread::spawn(move || {
            let cancel = CancelFlag::new();
            if let Err(error) = crate::apps::desktop::src::renderer::lib::feedbackReceipt::native_feedback_account_id(&http, host.as_deref(), &cancel) { crate::diagnostics::log::warn(&format!("Feedback login identity refresh failed: {error}")); }
        });
        ACTIVE.with_borrow_mut(|target| { if target.as_ref().is_some_and(|target| target.generation == self.target.generation) { target.take(); } });
        cx.refresh_windows();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.cancel.abort();
        ACTIVE.with_borrow_mut(|target| { if target.as_ref().is_some_and(|target| target.generation == self.target.generation) { target.take(); } });
        cx.refresh_windows();
    }
}

fn login_path(host: Option<&str>) -> String {
    host.map(|host| format!("/api/v1/hosts/{}/proxy/api/v1/oauth/login", crate::pathEncoding::url_escape_segment(host))).unwrap_or_else(|| "/api/v1/oauth/login".to_string())
}

impl Render for LoginView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::packages::app_ui::src::components::ui::{Button, Dialog};
        let th = theme(); let locale = self.locale;
        let mut body = div().flex().flex_col().gap_2();
        if let Some(host) = &self.target.host { body = body.child(div().text_size(px(12.)).text_color(th.muted).child(host.clone())); }
        let status = self.flow["status"].as_str().unwrap_or("failed");
        let key = match status { "starting" => "login.starting", "pending" => "login.oauth_hint", "authenticated" => "login.success", "denied" => "login.denied_title", "expired" | "cancelled" => "login.expired_title", _ => "login.error_hint" };
        body = body.child(t(locale, key));
        if status == "pending" {
            if let Some(code) = self.flow["user_code"].as_str() { body = body.child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(code.to_string())); }
            let left = self.flow["expires_in"].as_u64().unwrap_or(0).saturating_sub(self.started.elapsed().as_secs());
            body = body.child(format!("{}:{:02}", left / 60, left % 60));
            if let Some(uri) = self.flow["verification_uri_complete"].as_str().or(self.flow["verification_uri"].as_str()) {
                let uri = crate::apps::desktop::src::renderer::lib::native_open_in::login_url_with_source(uri);
                let copy = uri.clone();
                body = body.child(Button::NativeButton::new("feedback-login-open", Button::Props::default(), t(locale, "login.authorize"))
                    .on_click(move |_, _| crate::apps::desktop::src::renderer::lib::native_open_in::open_url(&uri)))
                    .child(Button::NativeButton::new("feedback-login-copy", Button::Props { variant: "secondary".into(), ..Default::default() }, t(locale, "common.copy"))
                        .on_click(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()))));
            }
        }
        if let Some(error) = self.error.as_deref().or(self.flow["error_message"].as_str()) { body = body.child(div().id("feedback-login-error").role(gpui_kit::Role::Alert).text_size(px(12.)).text_color(th.danger).child(error.to_string())); }
        let weak = cx.weak_entity();
        let mut footer = div().flex().gap_2();
        if self.error.is_some() || !matches!(status, "pending" | "starting" | "authenticated") {
            let retry = cx.weak_entity();
            footer = footer.child(Button::NativeButton::new("feedback-login-retry", Button::Props::default(), t(locale, "login.retry")).on_click(move |_, cx| { let _ = retry.update(cx, |this, cx| this.start(cx)); }));
        }
        let close = cx.weak_entity();
        footer = footer.child(Button::NativeButton::new("feedback-login-cancel", Button::Props { variant: "secondary".into(), ..Default::default() }, t(locale, "common.cancel")).on_click(move |_, cx| { let _ = close.update(cx, |this, cx| this.close(cx)); }));
        Dialog::NativeDialog::new("feedback-login-dialog", Dialog::Props { open: true, title: t(locale, "login.oauth_title").to_string(), topmost: true, ..Default::default() }, body)
            .foot(footer).on_update_open(move |open, _, cx| { if !open { let _ = weak.update(cx, |this, cx| this.close(cx)); } })
    }
}

impl Desktop {
    pub(crate) fn native_feedback_login_el(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let http = crate::apps::desktop::src::renderer::lib::daemonConnection::desktop_daemon_http().ok()?;
        let identity = std::sync::Arc::as_ptr(&http.token) as usize;
        let target = ACTIVE.with_borrow_mut(|active| {
            let state = requests().lock().unwrap_or_else(|error| error.into_inner());
            if active.as_ref().is_some_and(|target| target.identity != identity || state.claimed.get(&(target.identity, target.host.clone())) != Some(&target.generation)) { active.take(); }
            drop(state);
            if active.is_none() {
                let mut requests = requests().lock().unwrap_or_else(|error| error.into_inner());
                if let Some(index) = requests.queue.iter().position(|request| request.identity == identity) {
                    *active = requests.queue.remove(index).map(|mut target| { target.owner = Some(cx.entity_id()); target });
                }
            }
            active.as_ref().filter(|target| target.owner == Some(cx.entity_id())).cloned()
        })?;
        let locale = self.locale();
        let owner = cx.weak_entity();
        let view = window.use_keyed_state(("feedback-login-view", target.generation), cx, |_, cx| LoginView::new(owner, target, http, locale, cx));
        Some(view.into_any_element())
    }
}

pub(crate) fn login_open() -> bool { ACTIVE.with_borrow(|active| active.is_some()) }
