use super::*;
use super::platform_common::{Snapshot, Transfer};
use super::private_files::PrivateFiles;
use super::spool::{Spool, range_offset};
use glib::prelude::*;
use gtk::prelude::*;
use gio::prelude::*;
use webkit2gtk::{Download, DownloadExt, PolicyDecisionExt, PolicyDecisionType, URIRequest, URIRequestExt, URIResponseExt, WebContext, WebContextExt, WebView as GtkWebView, WebViewExt};
use wry::WebViewExtUnix;
use std::rc::Weak;

struct State {
    tab: String,
    source: String,
    operation: Option<Download>,
    request: Option<URIRequest>,
    request_view: Option<GtkWebView>,
    signals: Vec<glib::SignalHandlerId>,
    snapshot: Snapshot,
    method: String,
    spool: Option<Spool>,
    payload: PathBuf,
    segment_base: u64,
    requested_offset: u64,
    requesting: bool,
    validator: String,
    identity: Value,
    id: String,
    response_ready: bool,
    destination_sent: bool,
    source_complete: bool,
    source_error: Option<String>,
    source_retryable: bool,
    archive_revision: u64,
    started: bool,
    limit: Option<i64>,
    archived_at: Instant,
    cleaned: bool,
    stopped: bool,
}
impl State {
    fn clear_operation(&mut self) {
        if let Some(operation) = self.operation.take() {
            for signal in self.signals.drain(..) { operation.disconnect(signal); }
            operation.cancel();
        }
        self.request_view.take();
    }
}
impl Drop for State { fn drop(&mut self) { self.clear_operation(); } }
struct Retry { id: String, tab: String, url: String, requested: bool, at: Instant }
struct RequestOwner { tab: String, id: Option<String>, state: Option<Rc<RefCell<State>>>, view: GtkWebView, at: Instant }
thread_local! {
    static TABS: RefCell<HashMap<usize, String>> = RefCell::new(HashMap::new());
    static CONTEXTS: RefCell<HashMap<usize, (WebContext, glib::SignalHandlerId)>> = RefCell::new(HashMap::new());
    static PROFILE: RefCell<Option<GtkWebView>> = const { RefCell::new(None) };
    static REQUESTS: RefCell<HashMap<usize, RequestOwner>> = RefCell::new(HashMap::new());
    static STATES: RefCell<Vec<Weak<RefCell<State>>>> = const { RefCell::new(Vec::new()) };
    static RETRIES: RefCell<VecDeque<Retry>> = const { RefCell::new(VecDeque::new()) };
    static ARCHIVES: RefCell<PrivateFiles> = RefCell::new(PrivateFiles::default());
}

pub(super) fn install(raw: &wry::WebView, tab: &str) -> Result<(), String> {
    let view = raw.webview();
    let context = view.context().ok_or("WebKit browser context missing")?;
    TABS.with(|tabs| tabs.borrow_mut().insert(view.as_ptr() as usize, tab.to_string()));
    PROFILE.with(|profile| { if profile.borrow().is_none() { *profile.borrow_mut() = Some(view.clone()); } });
    CONTEXTS.with(|contexts| {
        let key = context.as_ptr() as usize;
        let mut contexts = contexts.borrow_mut();
        if !contexts.contains_key(&key) {
            let signal = context.connect_download_started(move |_, operation| {
                let view = operation.web_view();
                let key = view.as_ref().map(|view| view.as_ptr() as usize).unwrap_or(0);
                let request = REQUESTS.with(|requests| requests.borrow_mut().remove(&key));
                if let Some(request) = request {
                    if let Some(state) = request.state {
                        if state.borrow().stopped || state.borrow().snapshot.terminal { operation.cancel(); return; }
                        state.borrow_mut().requesting = false;
                        bind(&state, operation); state.borrow_mut().request_view = Some(request.view);
                    }
                    else { adopt(&request.tab, &request.view, operation, request.id); }
                } else if let Some(tab) = TABS.with(|tabs| tabs.borrow().get(&key).cloned()) {
                    if let Some(view) = view { adopt(&tab, &view, operation, None); }
                    else { operation.cancel(); }
                } else { operation.cancel(); }
            });
            contexts.insert(key, (context, signal));
        }
    });
    Ok(())
}

fn new_state(tab: &str, source: &str, url: String, method: String) -> Rc<RefCell<State>> {
    Rc::new(RefCell::new(State {
        tab: tab.to_string(), source: source.to_string(), operation: None, request: None, request_view: None, signals: Vec::new(),
        snapshot: Snapshot { url: url.clone(), chain: vec![url], state: "progressing".to_string(), ..Default::default() },
        method, spool: None, payload: private_files::root().join(format!("{}.payload", uuid_v4_string())), segment_base: 0, requested_offset: 0, requesting: false, validator: String::new(),
        identity: Value::Null, id: String::new(), response_ready: false, destination_sent: false, source_complete: false, source_error: None,
        source_retryable: false, archive_revision: 0, started: false, limit: None, archived_at: Instant::now(), cleaned: false, stopped: false,
    }))
}

fn adopt(tab: &str, view: &GtkWebView, operation: &Download, retry: Option<String>) {
    let url = operation.request().and_then(|request| request.uri()).map(|uri| uri.to_string()).unwrap_or_default();
    let method = operation.request().and_then(|request| request.http_method()).map(|method| method.to_string()).unwrap_or_default();
    let source = view.uri().map(|uri| uri.to_string()).unwrap_or_else(|| url.clone());
    let state = new_state(tab, &source, url, method);
    bind(&state, operation);
    state.borrow_mut().request_view = Some(view.clone());
    STATES.with(|states| states.borrow_mut().push(Rc::downgrade(&state)));
    if let Err(error) = platform_common::enqueue(tab, &source, Box::new(LinuxTransfer(state)), retry) {
        operation.cancel();
        download_notice(NativeDownloadNotice { tab_id: tab.to_string(), id: None, filename: String::new(), origin: download_origin(&source), outcome: "cancelled".to_string(), message: error, path: None });
    }
}

fn bind(state: &Rc<RefCell<State>>, operation: &Download) {
    state.borrow_mut().clear_operation();
    state.borrow_mut().operation = Some(operation.clone());
    if let Some(request) = operation.request() { state.borrow_mut().request = Some(request); }
    let weak = Rc::downgrade(state);
    let destination = operation.connect_decide_destination(move |operation, suggested| {
        let Some(state) = weak.upgrade() else { operation.cancel(); return true; };
        let Some(response) = operation.response() else { operation.cancel(); return true; };
        let mut state = state.borrow_mut();
        let headers = response.http_headers();
        let header = |key: &str| headers.as_ref().and_then(|headers| headers.one(key)).map(|value| value.to_string()).unwrap_or_default();
        let etag = header("ETag");
        let modified = header("Last-Modified");
        let validator = if state.requested_offset > 0 && !state.validator.starts_with('"') { modified.clone() }
            else if !etag.is_empty() && !etag.starts_with("W/") { etag.clone() } else { modified.clone() };
        let offset = if state.snapshot.url.starts_with("blob:") { Ok(0) } else { range_offset(response.status_code(), Some(&header("Content-Range")), state.requested_offset, &state.validator, &validator) };
        match offset {
            Ok(offset) => {
                state.segment_base = offset;
                state.snapshot.received = offset;
                state.snapshot.total = if response.status_code() == 206 { header("Content-Range").split_once('/').and_then(|(_, length)| length.parse::<u64>().ok()).unwrap_or(0) } else { response.content_length() };
                state.snapshot.filename = data::basename(suggested);
                state.snapshot.mime = response.mime_type().map(|mime| mime.to_string()).unwrap_or_default();
                state.snapshot.etag = etag; state.snapshot.modified = modified;
                let encoding = header("Content-Encoding");
                let encoded = !encoding.is_empty() && !encoding.eq_ignore_ascii_case("identity");
                if encoded { state.snapshot.total = 0; }
                state.validator = if !encoded { validator } else { String::new() };
                if !encoding.is_empty() && !encoding.eq_ignore_ascii_case("identity") && offset > 0 { state.source_error = Some("Encoded browser download cannot resume at a byte offset".to_string()); }
                if let Some(uri) = response.uri() {
                    let uri = uri.to_string();
                    if !safe_download_url(&uri, &state.source) { state.source_error = Some("Browser download redirect source is not allowed".to_string()); }
                    if state.snapshot.chain.len() < 16 && !state.snapshot.chain.contains(&uri) { state.snapshot.chain.push(uri); }
                }
                state.response_ready = true;
                if state.started { start_spool(&mut state); }
            },
            Err(error) => { state.source_error = Some(error); state.snapshot.terminal = true; state.snapshot.state = "interrupted".to_string(); },
        }
        let rejected = state.source_error.is_some();
        drop(state);
        if rejected { operation.cancel(); }
        true
    });
    let weak = Rc::downgrade(state);
    let bytes = operation.connect_received_data(move |operation, _| {
        let Some(state) = weak.upgrade() else { return; };
        let mut state = state.borrow_mut();
        if let Some(spool) = &state.spool { spool.wake(); }
        if state.limit.is_some_and(|limit| operation.received_data_length().saturating_add(state.segment_base) > limit as u64) {
            state.source_error = Some("Agent browser download byte limit exceeded".to_string());
            state.snapshot.state = "cancelled".to_string(); state.snapshot.terminal = true; state.stopped = true;
            if let Some(spool) = &state.spool { spool.source_finished(state.source_error.clone()); }
            drop(state); operation.cancel();
        }
    });
    let weak = Rc::downgrade(state);
    let failed = operation.connect_failed(move |_, error| {
        if let Some(state) = weak.upgrade() {
            let mut state = state.borrow_mut();
            if !state.stopped && state.source_error.is_none() { state.source_error = Some(error.to_string()); state.source_retryable = true; }
            if let Some(spool) = &state.spool { spool.source_finished(state.source_error.clone()); }
        }
    });
    let weak = Rc::downgrade(state);
    let finished = operation.connect_finished(move |operation| {
        if let Some(state) = weak.upgrade() {
            let mut state = state.borrow_mut();
            if state.source_error.is_none() && state.snapshot.total > 0 && operation.received_data_length().saturating_add(state.segment_base) != state.snapshot.total { state.source_error = Some("Browser download body length differs from its response".to_string()); }
            state.source_complete = state.source_error.is_none();
            if let Some(spool) = &state.spool { spool.source_finished(state.source_error.clone()); }
        }
    });
    state.borrow_mut().signals = vec![destination, bytes, failed, finished];
}

fn start_spool(state: &mut State) {
    if state.spool.is_some() || state.snapshot.path.is_empty() || !state.response_ready { return; }
    let source_offset = state.snapshot.received.saturating_sub(state.segment_base);
    state.spool = Some(Spool::start(state.payload.clone(), state.snapshot.path.clone(), state.snapshot.received, source_offset, state.identity.clone(), state.source_complete, state.snapshot.total, state.limit));
}

fn network_resumable(state: &State) -> bool {
    state.method == "GET" && !state.validator.is_empty() && super::super::browser_view::is_allowed_browser_url(&state.snapshot.url)
}

fn save_archive(state: &Rc<RefCell<State>>, force: bool) -> Result<(), String> {
    let mut state = state.borrow_mut();
    if state.id.is_empty() || state.cleaned || (!force && ((!state.destination_sent && !state.source_complete) || state.archived_at.elapsed() < Duration::from_secs(1))) { return Ok(()); }
    let metadata = json!({ "platform": "linux", "path": state.snapshot.path, "url": state.snapshot.url, "chain": state.snapshot.chain,
        "filename": state.snapshot.filename, "mime": state.snapshot.mime, "received": state.snapshot.received, "total": state.snapshot.total,
        "etag": state.snapshot.etag, "modified": state.snapshot.modified, "method": state.method, "payload": state.payload, "segmentBase": state.segment_base,
        "identity": state.identity, "complete": state.source_complete, "validator": state.validator, "source": download_origin(&state.source) });
    state.archived_at = Instant::now();
    match ARCHIVES.with(|archives| archives.borrow_mut().save(&state.id, metadata, Vec::new())) {
        Ok(revision) => { state.archive_revision = revision; Ok(()) },
        Err(error) => { private_files::report_error(&state.id, &error); state.snapshot.error = Some(error.clone()); Err(error) },
    }
}

fn discard_files(state: &Rc<RefCell<State>>) {
    let (id, payload) = {
        let mut state = state.borrow_mut();
        if state.cleaned { return; }
        state.cleaned = true;
        if let Some(mut spool) = state.spool.take() { spool.stop(false); }
        state.clear_operation();
        (state.id.clone(), state.payload.clone())
    };
    let queued = ARCHIVES.with(|archives| {
        let mut archives = archives.borrow_mut();
        let remove = if id.is_empty() { Ok(()) } else { archives.remove(&id) };
        let unlink = archives.unlink(&payload);
        for result in [&remove, &unlink] { if let Err(error) = result { private_files::report_error(&id, error); } }
        remove.is_ok() && unlink.is_ok()
    });
    if !queued { state.borrow_mut().cleaned = false; }
}

struct LinuxTransfer(Rc<RefCell<State>>);
impl Transfer for LinuxTransfer {
    fn snapshot(&mut self) -> Snapshot {
        let mut state = self.0.borrow_mut();
        let status = state.spool.as_ref().map(Spool::status);
        if let Some(status) = status {
            state.snapshot.received = status.published;
            state.snapshot.paused = status.paused;
            if !status.identity.is_null() { state.identity = status.identity; }
            if status.ready && !state.destination_sent && !state.source_complete && state.operation.is_some() {
                match ARCHIVES.with(|archives| archives.borrow_mut().saved(&state.id, state.archive_revision)) {
                    Ok(true) => {
                        let uri = gio::File::for_path(&state.payload).uri();
                        state.destination_sent = true;
                        let operation = state.operation.clone();
                        drop(state);
                        if let Some(operation) = operation { operation.set_allow_overwrite(false); operation.set_destination(&uri); }
                        state = self.0.borrow_mut();
                    },
                    Ok(false) => {},
                    Err(error) => {
                        state.source_error = Some(error); state.source_retryable = false;
                        state.clear_operation();
                        if let Some(spool) = &state.spool { spool.source_finished(state.source_error.clone()); }
                    },
                }
            }
            if status.complete {
                state.snapshot.state = "completed".to_string(); state.snapshot.terminal = true;
                state.snapshot.total = state.snapshot.received;
            } else if status.terminal && !state.stopped {
                state.snapshot.state = if status.cancelled { "cancelled" } else { "interrupted" }.to_string();
                state.snapshot.error = status.error.or_else(|| state.source_error.clone());
                state.snapshot.terminal = status.cancelled || !(state.source_retryable && network_resumable(&state));
            }
        } else if let Some(error) = state.source_error.clone() {
            state.snapshot.error = Some(error); state.snapshot.state = "interrupted".to_string();
            state.snapshot.terminal = !(state.source_retryable && network_resumable(&state));
        }
        let recoverable = state.source_complete || network_resumable(&state);
        state.snapshot.resumable = !state.stopped && !state.snapshot.terminal && !state.requesting && recoverable && (state.snapshot.paused || state.snapshot.state == "interrupted");
        state.snapshot.pausable = !state.stopped && !state.snapshot.terminal && !state.requesting && !state.snapshot.paused && recoverable && state.spool.as_ref().is_some_and(|spool| { let status = spool.status(); status.ready && !status.terminal });
        let snapshot = state.snapshot.clone();
        let discard = snapshot.terminal && snapshot.state == "cancelled";
        let completed = snapshot.terminal && snapshot.state == "completed";
        drop(state);
        if discard { discard_files(&self.0); } else if let Err(error) = save_archive(&self.0, completed) { self.0.borrow_mut().snapshot.error = Some(error); }
        snapshot
    }
    fn configure(&mut self, path: &str, id: &str, limit: Option<i64>, identity: &Value) -> Result<(), String> {
        let mut state = self.0.borrow_mut();
        if !state.id.is_empty() && state.snapshot.path != path { return Err("Browser download resume target changed".to_string()); }
        if state.identity.is_null() && !identity.is_null() { state.identity = json!({ "dev": identity["stats"]["dev"], "ino": identity["stats"]["ino"], "accepted": identity }); }
        state.snapshot.path = path.to_string(); state.id = id.to_string(); state.limit = limit;
        drop(state);
        save_archive(&self.0, true)
    }
    fn start(&mut self) -> Result<(), String> {
        let mut state = self.0.borrow_mut(); state.started = true;
        if state.source_complete || state.operation.is_some() { start_spool(&mut state); return Ok(()); }
        drop(state);
        request_resume(&self.0)
    }
    fn pause(&mut self) -> bool {
        let mut state = self.0.borrow_mut();
        if state.stopped || state.requesting || state.snapshot.terminal || state.snapshot.paused || (!state.source_complete && !network_resumable(&state)) || !state.spool.as_ref().is_some_and(Spool::pause) { return false; }
        state.snapshot.paused = true;
        if !state.source_complete {
            if let Some(mut spool) = state.spool.take() {
                spool.stop(false);
                let status = spool.status(); state.snapshot.received = status.published;
                if !status.identity.is_null() { state.identity = status.identity; }
            }
            state.clear_operation();
        }
        drop(state);
        if let Err(error) = save_archive(&self.0, true) { self.0.borrow_mut().snapshot.error = Some(error); }
        true
    }
    fn resume(&mut self) -> bool {
        let snapshot = self.snapshot();
        if !snapshot.resumable { return false; }
        if self.0.borrow().spool.as_ref().is_some_and(|spool| { let status = spool.status(); status.paused && !status.terminal && spool.resume() }) { return true; }
        match request_resume(&self.0) {
            Ok(()) => true,
            Err(error) => { self.0.borrow_mut().snapshot.error = Some(error.clone()); platform_common::retry_failed(&self.0.borrow().id, &self.0.borrow().tab, &self.0.borrow().snapshot.url, error); false },
        }
    }
    fn cancel(&mut self) -> bool {
        cancel_requests(&self.0);
        let mut state = self.0.borrow_mut();
        if state.snapshot.terminal && state.snapshot.state == "completed" { return false; }
        state.stopped = true; state.snapshot.state = "cancelled".to_string(); state.snapshot.terminal = true; state.snapshot.resumable = false;
        if let Some(mut spool) = state.spool.take() { spool.stop(true); let status = spool.status(); state.snapshot.received = status.published; if !status.identity.is_null() { state.identity = status.identity; } }
        state.clear_operation();
        drop(state);
        discard_files(&self.0);
        true
    }
    fn shutdown(&mut self) {
        cancel_requests(&self.0);
        if self.0.borrow().stopped { return; }
        {
            let mut state = self.0.borrow_mut(); state.stopped = true;
            if let Some(mut spool) = state.spool.take() { spool.stop(false); let status = spool.status(); state.snapshot.received = status.published; if !status.identity.is_null() { state.identity = status.identity; } }
            state.clear_operation();
        }
        if let Err(error) = save_archive(&self.0, true) { self.0.borrow_mut().snapshot.error = Some(error); }
    }
    fn finalize(&mut self) { discard_files(&self.0); }
}

fn cancel_requests(state: &Rc<RefCell<State>>) {
    let removed = REQUESTS.with(|requests| {
        let mut requests = requests.borrow_mut();
        let keys = requests.iter().filter(|(_, request)| request.state.as_ref().is_some_and(|current| Rc::ptr_eq(current, state))).map(|(key, _)| *key).collect::<Vec<_>>();
        keys.into_iter().filter_map(|key| requests.remove(&key)).collect::<Vec<_>>()
    });
    state.borrow_mut().requesting = false;
    for request in removed { request.view.stop_loading(); }
}

fn request_resume(state: &Rc<RefCell<State>>) -> Result<(), String> {
    {
        let mut state = state.borrow_mut();
        if state.stopped || state.cleaned || state.requesting { return Err("Browser download recovery request is pending or closed".to_string()); }
        if let Some(mut spool) = state.spool.take() {
            spool.stop(false);
            let status = spool.status(); state.snapshot.received = status.published;
            if !status.identity.is_null() { state.identity = status.identity; }
        }
        if state.source_complete {
            state.snapshot.paused = false; state.snapshot.terminal = false; state.snapshot.state = "progressing".to_string(); state.snapshot.error = None;
            start_spool(&mut state); return Ok(());
        }
        if state.method != "GET" || !super::super::browser_view::is_allowed_browser_url(&state.snapshot.url) { return Err("The original POST or blob source is still required to finish this browser download".to_string()); }
        state.clear_operation();
        state.requested_offset = state.snapshot.received;
        if state.requested_offset > 0 && state.validator.is_empty() { state.requested_offset = 0; state.snapshot.received = 0; }
        let previous = std::mem::replace(&mut state.payload, private_files::root().join(format!("{}.payload", uuid_v4_string())));
        if let Err(error) = ARCHIVES.with(|archives| archives.borrow_mut().unlink(&previous)) { private_files::report_error(&state.id, &error); }
        state.source_error = None; state.source_retryable = false; state.response_ready = false; state.destination_sent = false; state.requesting = true;
        state.snapshot.paused = false; state.snapshot.terminal = false; state.snapshot.state = "progressing".to_string(); state.snapshot.error = None;
    }
    if let Err(error) = save_archive(state, true) { state.borrow_mut().requesting = false; return Err(error); }
    let (tab, url, offset, validator) = { let state = state.borrow(); (state.tab.clone(), state.snapshot.url.clone(), state.requested_offset, state.validator.clone()) };
    let result = start_request(&tab, None, &url, offset, &validator, Some(state.clone()));
    if let Err(error) = &result { let mut state = state.borrow_mut(); state.requesting = false; state.snapshot.state = "interrupted".to_string(); state.snapshot.error = Some(error.clone()); }
    result
}

fn start_request(tab: &str, id: Option<String>, url: &str, offset: u64, validator: &str, state: Option<Rc<RefCell<State>>>) -> Result<(), String> {
    let profile = PROFILE.with(|profile| profile.borrow().clone()).ok_or("Browser download profile unavailable")?;
    let view = GtkWebView::with_related_view(&profile);
    view.connect_authenticate(move |_, request| profile.emit_by_name::<bool>("authenticate", &[&request]));
    view.connect_decide_policy(|_, decision, kind| {
        if kind == PolicyDecisionType::Response { decision.download(); true } else { false }
    });
    let request = state.as_ref().and_then(|state| state.borrow().request.clone()).unwrap_or_else(|| URIRequest::new(url));
    let headers = request.http_headers().ok_or("Browser download HTTP headers unavailable")?;
    headers.replace("Accept-Encoding", "identity");
    if offset > 0 { headers.replace("Range", &format!("bytes={offset}-")); headers.replace("If-Range", validator); }
    else { headers.remove("Range"); headers.remove("If-Range"); }
    let key = view.as_ptr() as usize;
    REQUESTS.with(|requests| requests.borrow_mut().insert(key, RequestOwner { tab: tab.to_string(), id, state, view: view.clone(), at: Instant::now() }));
    view.load_request(&request);
    Ok(())
}

pub(super) fn retry_metadata_known(id: &str) -> bool { ARCHIVES.with(|archives| archives.borrow().summary(id).is_some()) }

pub(super) fn retry_mode(id: &str, url: &str) -> Result<&'static str, String> {
    ARCHIVES.with(|archives| {
        let archives = archives.borrow();
        let summary = archives.summary(id).ok_or("Browser download resume archive is unavailable or still loading")?;
        let metadata = &summary.metadata;
        if metadata["platform"] != "linux" || metadata["url"].as_str().is_none_or(|source| public_download_url(source) != url) || !private_files::valid_payload(&private_files::root(), Path::new(metadata["payload"].as_str().unwrap_or_default())) || !Path::new(metadata["path"].as_str().unwrap_or_default()).is_absolute() { return Err("Browser download resume archive does not match this record".to_string()); }
        if metadata["complete"] == true && summary.payload_present { return Ok("cached"); }
        if metadata["method"] != "GET" || !super::super::browser_view::is_allowed_browser_url(url) { return Err("WebKit cannot recreate an incomplete POST or blob download after its original request has ended".to_string()); }
        let offset = metadata["received"].as_u64().unwrap_or(0);
        let total = metadata["total"].as_u64().unwrap_or(0);
        Ok(if metadata["complete"] != true && offset > 0 && (total == 0 || offset < total) && metadata["validator"].as_str().is_some_and(|value| !value.is_empty()) { "range" } else { "restart" })
    })
}

pub(super) struct RetrySession { id: String, tab: String }
impl RetrySession {
    pub fn new(id: &str, tab: Option<&str>) -> Result<Self, String> {
        if !PROFILE.with(|profile| profile.borrow().is_some()) { return Err("Browser download profile unavailable".to_string()); }
        Ok(Self { id: id.to_string(), tab: tab.unwrap_or("native-download-retry-host").to_string() })
    }
}
impl BrowserDownloadSession for RetrySession {
    fn supports_interrupted_downloads(&self) -> bool { false }
    fn createInterruptedDownload(&mut self, options: &InterruptedDownloadOptions) -> bool { options.urlChain.first().is_some_and(|url| self.downloadURL(url)) }
    fn downloadURL(&mut self, url: &str) -> bool {
        if retry_metadata_known(&self.id) { if let Err(error) = retry_mode(&self.id, url) { platform_common::retry_failed(&self.id, &self.tab, url, error); return false; } }
        RETRIES.with(|queue| { let mut queue = queue.borrow_mut();
            if queue.len() >= NATIVE_DOWNLOAD_LIMIT || queue.iter().any(|retry| retry.id == self.id) { return false; }
            queue.push_back(Retry { id: self.id.clone(), tab: self.tab.clone(), url: url.to_string(), requested: false, at: Instant::now() }); true
        })
    }
}

pub(super) fn poll() {
    ARCHIVES.with(|archives| archives.borrow_mut().poll());
    let expired = REQUESTS.with(|requests| { let mut requests = requests.borrow_mut(); let keys = requests.iter().filter(|(_, request)| request.at.elapsed() >= Duration::from_secs(60)).map(|(key, _)| *key).collect::<Vec<_>>(); keys.into_iter().filter_map(|key| requests.remove(&key)).collect::<Vec<_>>() });
    for request in expired {
        request.view.stop_loading();
        if let Some(state) = request.state { let mut state = state.borrow_mut(); state.requesting = false; state.source_error = Some("Browser download recovery request expired".to_string()); state.snapshot.state = "interrupted".to_string(); state.snapshot.terminal = true; state.snapshot.resumable = false; }
        if let Some(id) = request.id { platform_common::retry_failed(&id, &request.tab, "", "Browser download retry request expired".to_string()); }
    }
    STATES.with(|states| states.borrow_mut().retain(|state| state.strong_count() != 0));
    let retry = RETRIES.with(|queue| queue.borrow_mut().pop_front());
    let Some(mut retry) = retry else { return; };
    if retry.at.elapsed() > Duration::from_secs(60) { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "Browser download retry expired".to_string()); return; }
    if !retry.requested {
        match ARCHIVES.with(|archives| archives.borrow_mut().load(&retry.id)) {
            Ok(()) => { retry.requested = true; RETRIES.with(|queue| queue.borrow_mut().push_back(retry)); },
            Err(error) => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error),
        }
        return;
    }
    let Some(result) = ARCHIVES.with(|archives| archives.borrow_mut().take(&retry.id)) else { RETRIES.with(|queue| queue.borrow_mut().push_back(retry)); return; };
    match result {
        Ok(Some(archive)) if archive.metadata["platform"] == "linux" && archive.metadata["url"].as_str().is_some_and(|url| public_download_url(url) == retry.url) && private_files::valid_payload(&private_files::root(), Path::new(archive.metadata["payload"].as_str().unwrap_or_default())) => {
            let mode = match retry_mode(&retry.id, &retry.url) { Ok(mode) => mode, Err(error) => { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error); return; } };
            let metadata = archive.metadata;
            let source = metadata["source"].as_str().unwrap_or(&retry.url);
            let state = new_state(&retry.tab, source, metadata["url"].as_str().unwrap_or(&retry.url).to_string(), metadata["method"].as_str().unwrap_or_default().to_string());
            {
                let mut state = state.borrow_mut();
                state.id = retry.id.clone(); state.snapshot.path = metadata["path"].as_str().unwrap_or_default().to_string(); state.snapshot.filename = metadata["filename"].as_str().unwrap_or_default().to_string();
                state.snapshot.mime = metadata["mime"].as_str().unwrap_or_default().to_string(); state.snapshot.received = metadata["received"].as_u64().unwrap_or(0); state.snapshot.total = metadata["total"].as_u64().unwrap_or(0);
                state.snapshot.etag = metadata["etag"].as_str().unwrap_or_default().to_string(); state.snapshot.modified = metadata["modified"].as_str().unwrap_or_default().to_string();
                state.validator = metadata["validator"].as_str().unwrap_or_default().to_string();
                state.snapshot.chain = metadata["chain"].as_array().map(|chain| chain.iter().filter_map(Value::as_str).take(16).map(str::to_string).collect()).unwrap_or_else(|| vec![retry.url.clone()]);
                state.identity = metadata["identity"].clone(); state.payload = PathBuf::from(metadata["payload"].as_str().unwrap_or_default()); state.source_complete = mode == "cached"; state.segment_base = metadata["segmentBase"].as_u64().unwrap_or(0); state.response_ready = state.source_complete;
                if mode == "restart" { state.snapshot.received = 0; state.validator.clear(); }
            }
            STATES.with(|states| states.borrow_mut().push(Rc::downgrade(&state)));
            if let Err(error) = platform_common::enqueue(&retry.tab, source, Box::new(LinuxTransfer(state)), Some(retry.id.clone())) { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error); }
        },
        Err(error) => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error),
        _ => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "Browser download resume archive is unavailable".to_string()),
    }
}

pub(super) fn reconcile_archives(keep: std::collections::HashSet<String>) -> Result<bool, String> { ARCHIVES.with(|archives| archives.borrow_mut().reconcile(keep)) }
pub(super) fn retain_archives(keep: &std::collections::HashSet<String>) { ARCHIVES.with(|archives| archives.borrow_mut().retain(keep)); }

pub(super) fn forget_record(id: &str) {
    RETRIES.with(|retries| retries.borrow_mut().retain(|retry| retry.id != id));
    if let Err(error) = ARCHIVES.with(|archives| archives.borrow_mut().remove(id)) { private_files::report_error(id, &error); }
}

pub(super) fn forget_tab(tab: &str) { TABS.with(|tabs| tabs.borrow_mut().retain(|_, value| value != tab)); }
pub(super) fn drain() { ARCHIVES.with(|archives| archives.borrow_mut().poll()); }

pub(super) fn shutdown() {
    RETRIES.with(|queue| queue.borrow_mut().clear()); REQUESTS.with(|requests| requests.borrow_mut().clear()); TABS.with(|tabs| tabs.borrow_mut().clear());
    let contexts = CONTEXTS.with(|contexts| std::mem::take(&mut *contexts.borrow_mut()));
    for (_, (context, signal)) in contexts { context.disconnect(signal); }
    PROFILE.with(|profile| profile.borrow_mut().take());
    ARCHIVES.with(|archives| archives.borrow_mut().shutdown());
}

pub(super) fn choose_folder() -> Result<Option<String>, String> { choose(None, gtk::FileChooserAction::SelectFolder) }
pub(super) fn save_path_dialog(path: &str) -> Result<Option<String>, String> { choose(Some(path), gtk::FileChooserAction::Save) }
fn choose(path: Option<&str>, action: gtk::FileChooserAction) -> Result<Option<String>, String> {
    let locale = crate::apps::desktop::src::main::shell::tray::tray_current_locale();
    let cancel = t(locale, "common.cancel");
    let accept = t(locale, "common.ok");
    let dialog = gtk::FileChooserDialog::with_buttons::<gtk::Window>(None, None, action, &[(cancel.as_ref(), gtk::ResponseType::Cancel), (accept.as_ref(), gtk::ResponseType::Accept)]);
    dialog.set_do_overwrite_confirmation(true);
    if let Some(path) = path { if let Some(parent) = Path::new(path).parent() { dialog.set_current_folder(parent); } dialog.set_current_name(&data::basename(path)); }
    let selected = dialog.run();
    let path = (selected == gtk::ResponseType::Accept).then(|| dialog.filename()).flatten().map(|path| path.to_string_lossy().to_string());
    dialog.close();
    Ok(path)
}
pub(super) struct NativeShell;
impl data::BrowserDownloadShell for NativeShell {
    fn openPath(&mut self, path: &str) -> String {
        gio::AppInfo::launch_default_for_uri(&gio::File::for_path(path).uri(), gio::AppLaunchContext::NONE).err().map(|error| error.to_string()).unwrap_or_default()
    }
    fn showItemInFolder(&mut self, path: &str) {
        let uri = gio::File::for_path(path).uri().to_string();
        gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |connection| {
            match connection {
                Ok(connection) => {
                    use glib::variant::ToVariant;
                    connection.call(Some("org.freedesktop.FileManager1"), "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1", "ShowItems", Some(&(vec![uri], "").to_variant()), None, gio::DBusCallFlags::NONE, 3000, gio::Cancellable::NONE, |result| {
                        if let Err(error) = result { crate::apps::desktop::src::main::diagnostics::log::warn(&error.to_string()); }
                    });
                },
                Err(error) => crate::apps::desktop::src::main::diagnostics::log::warn(&error.to_string()),
            }
        });
    }
}
pub(super) struct NativeDialogs;
impl data::BrowserDownloadDialogs for NativeDialogs {
    fn showMessageBox(&mut self, options: &data::MessageBoxOptions) -> i64 {
        let dialog = gtk::MessageDialog::builder().text(&options.message).secondary_text(&options.detail).title(&options.title).modal(true).build();
        for (index, label) in options.buttons.iter().enumerate() { dialog.add_button(label, gtk::ResponseType::Other(index as u16)); }
        dialog.set_default_response(gtk::ResponseType::Other(options.defaultId as u16));
        let response = dialog.run(); dialog.close();
        if let gtk::ResponseType::Other(index) = response { index as i64 } else { options.cancelId }
    }
}
