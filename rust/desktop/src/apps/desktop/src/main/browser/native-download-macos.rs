use super::*;
use super::platform_common::{Snapshot, Transfer};
use super::private_files::PrivateFiles;
use block2::{DynBlock, RcBlock};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly, Message};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2_foundation::{MainThreadMarker, NSData, NSError, NSHTTPURLResponse, NSObject, NSObjectProtocol, NSProgressReporting, NSString, NSURL, NSURLRequest, NSURLResponse, NSURLAuthenticationChallenge, NSURLCredential, NSURLSessionAuthChallengeDisposition};
use objc2_web_kit::{WKDownload, WKDownloadDelegate, WKDownloadRedirectPolicy, WKNavigationAction, WKNavigationDelegate, WKNavigationResponse, WKWebView};
use objc2_app_kit::{NSAlert, NSOpenPanel, NSSavePanel, NSWorkspace};
use std::ptr::NonNull;
use std::rc::Weak;
use wry::WebViewExtMacOS;

type Destination = RcBlock<dyn Fn(*mut NSURL)>;
struct State {
    view: Retained<WKWebView>,
    operation: Option<Retained<WKDownload>>,
    delegate: Option<Retained<DownloadDelegate>>,
    destination: Option<Destination>,
    snapshot: Snapshot,
    resume_data: Option<Retained<NSData>>,
    payload: PathBuf,
    identity: Value,
    source_complete: bool,
    starting: bool,
    publish_job: Option<String>,
    archive_removal: bool,
    method: String,
    id: String,
    limit: Option<i64>,
    pausing: bool,
    resuming: bool,
    stopped: bool,
    archived: bool,
    archive_revision: u64,
    closed: bool,
}
impl Drop for State {
    fn drop(&mut self) {
        if let Some(handler) = self.destination.take() { handler.call((std::ptr::null_mut(),)); }
        if let Some(operation) = self.operation.take() {
            unsafe { operation.setDelegate(None); if !self.source_complete && !self.snapshot.terminal { operation.cancel(None); } }
        }
    }
}
struct DownloadIvars { state: Weak<RefCell<State>> }
struct NavigationIvars { tab: String, forward: Retained<ProtocolObject<dyn WKNavigationDelegate>> }

fn current_state(weak: &Weak<RefCell<State>>, download: &WKDownload) -> Option<Rc<RefCell<State>>> {
    let state = weak.upgrade()?;
    let current = { let state = state.borrow(); !state.closed && state.operation.as_ref().is_some_and(|operation| std::ptr::eq(&**operation, download)) };
    current.then_some(state)
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = NavigationIvars]
    #[name = "KimiNativeDownloadNavigationDelegate"]
    struct NavigationDelegate;
    unsafe impl NSObjectProtocol for NavigationDelegate {}
    unsafe impl WKNavigationDelegate for NavigationDelegate {
        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_download(&self, view: &WKWebView, _action: &WKNavigationAction, download: &WKDownload) { adopt(&self.ivars().tab, view, download, None); }
        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_download(&self, view: &WKWebView, _response: &WKNavigationResponse, download: &WKDownload) { adopt(&self.ivars().tab, view, download, None); }
    }
    impl NavigationDelegate {
        #[unsafe(method(respondsToSelector:))]
        fn responds(&self, selector: Sel) -> bool {
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.ivars().forward.respondsToSelector(selector)
        }
        #[unsafe(method(forwardingTargetForSelector:))]
        fn forward(&self, selector: Sel) -> *mut AnyObject {
            if self.ivars().forward.respondsToSelector(selector) { &*self.ivars().forward as *const _ as *mut AnyObject }
            else { std::ptr::null_mut() }
        }
    }
);

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DownloadIvars]
    #[name = "KimiNativeDownloadDelegate"]
    struct DownloadDelegate;
    unsafe impl NSObjectProtocol for DownloadDelegate {}
    unsafe impl WKDownloadDelegate for DownloadDelegate {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn destination(&self, download: &WKDownload, response: &NSURLResponse, filename: &NSString, completion: &DynBlock<dyn Fn(*mut NSURL)>) {
            let Some(state) = current_state(&self.ivars().state, download) else { completion.call((std::ptr::null_mut(),)); return; };
            {
                let mut state = state.borrow_mut();
                if state.closed || state.stopped { drop(state); completion.call((std::ptr::null_mut(),)); return; }
                state.snapshot.filename = data::basename(&filename.to_string());
                state.snapshot.total = response.expectedContentLength().max(0) as u64;
                state.snapshot.mime = response.MIMEType().map(|value| value.to_string()).unwrap_or_default();
                if let Some(http) = response.downcast_ref::<NSHTTPURLResponse>() {
                    state.snapshot.etag = http.valueForHTTPHeaderField(&NSString::from_str("ETag")).map(|value| value.to_string()).unwrap_or_default();
                    state.snapshot.modified = http.valueForHTTPHeaderField(&NSString::from_str("Last-Modified")).map(|value| value.to_string()).unwrap_or_default();
                }
                state.destination = Some(completion.copy());
                state.archived = false;
            }
        }
        #[unsafe(method(download:willPerformHTTPRedirection:newRequest:decisionHandler:))]
        fn redirected(&self, download: &WKDownload, _response: &NSHTTPURLResponse, request: &NSURLRequest, handler: &DynBlock<dyn Fn(WKDownloadRedirectPolicy)>) {
            if current_state(&self.ivars().state, download).is_none() { handler.call((WKDownloadRedirectPolicy::Cancel,)); return; }
            let url = request.URL().and_then(|url| url.absoluteString()).map(|url| url.to_string()).unwrap_or_default();
            let allowed = super::super::browser_view::is_allowed_browser_url(&url);
            if let Some(state) = current_state(&self.ivars().state, download) {
                let mut state = state.borrow_mut();
                if state.snapshot.chain.len() < 16 && !state.snapshot.chain.contains(&url) { state.snapshot.chain.push(url); }
            }
            handler.call((if allowed { WKDownloadRedirectPolicy::Allow } else { WKDownloadRedirectPolicy::Cancel },));
        }
        #[unsafe(method(download:didReceiveAuthenticationChallenge:completionHandler:))]
        fn authenticate(&self, download: &WKDownload, challenge: &NSURLAuthenticationChallenge, handler: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>) {
            if current_state(&self.ivars().state, download).is_none() { handler.call((NSURLSessionAuthChallengeDisposition::CancelAuthenticationChallenge, std::ptr::null_mut())); return; }
            if let Some(state) = current_state(&self.ivars().state, download) {
                let view = state.borrow().view.clone();
                if let Some(delegate) = unsafe { view.navigationDelegate() } {
                    if delegate.respondsToSelector(sel!(webView:didReceiveAuthenticationChallenge:completionHandler:)) {
                        unsafe { delegate.webView_didReceiveAuthenticationChallenge_completionHandler(&view, challenge, handler); }
                        return;
                    }
                }
            }
            handler.call((NSURLSessionAuthChallengeDisposition::PerformDefaultHandling, std::ptr::null_mut()));
        }
        #[unsafe(method(downloadDidFinish:))]
        fn finished(&self, download: &WKDownload) {
            if let Some(state) = current_state(&self.ivars().state, download) {
                let mut state = state.borrow_mut();
                if state.closed { return; }
                state.source_complete = true;
                state.snapshot.resumable = false;
                state.resume_data = None;
                state.archived = false;
            }
        }
        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn failed(&self, download: &WKDownload, error: &NSError, resume_data: Option<&NSData>) {
            if let Some(state) = current_state(&self.ivars().state, download) {
                let mut state = state.borrow_mut();
                if state.closed { return; }
                if let Some(data) = resume_data.filter(|data| data.length() > 0) { state.resume_data = Some(data.retain()); state.archived = false; }
                if state.pausing || state.snapshot.paused { return; }
                state.snapshot.state = "interrupted".to_string();
                state.snapshot.error = Some(error.localizedDescription().to_string());
                state.snapshot.resumable = state.resume_data.is_some();
                state.snapshot.terminal = !state.snapshot.resumable;
            }
        }
    }
);

struct TabHook { view: Retained<WKWebView>, navigation: Retained<NavigationDelegate> }
impl Drop for TabHook {
    fn drop(&mut self) { unsafe { self.view.setNavigationDelegate(Some(&self.navigation.ivars().forward)); } }
}
struct Retry { id: String, tab: String, url: String, requested: bool, at: Instant }
thread_local! {
    static TABS: RefCell<HashMap<String, TabHook>> = RefCell::new(HashMap::new());
    static PROFILE: RefCell<Option<Retained<WKWebView>>> = const { RefCell::new(None) };
    static STATES: RefCell<Vec<Weak<RefCell<State>>>> = const { RefCell::new(Vec::new()) };
    static ARCHIVES: RefCell<PrivateFiles> = RefCell::new(PrivateFiles::default());
    static RETRIES: RefCell<VecDeque<Retry>> = const { RefCell::new(VecDeque::new()) };
}

pub(super) fn install(raw: &wry::WebView, tab: &str) -> Result<(), String> {
    let mtm = MainThreadMarker::new().ok_or("WKDownload must be installed on the main thread")?;
    let view: Retained<WKWebView> = raw.webview().into_super();
    if !view.respondsToSelector(sel!(startDownloadUsingRequest:completionHandler:)) { return Err("WKDownload requires macOS 11.3 or newer".to_string()); }
    let forward = unsafe { view.navigationDelegate() }.ok_or("Browser navigation delegate missing")?;
    let this = NavigationDelegate::alloc(mtm).set_ivars(NavigationIvars { tab: tab.to_string(), forward });
    let navigation: Retained<NavigationDelegate> = unsafe { msg_send![super(this), init] };
    unsafe { view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*navigation))); }
    PROFILE.with(|profile| { if profile.borrow().is_none() { *profile.borrow_mut() = Some(view.clone()); } });
    TABS.with(|tabs| tabs.borrow_mut().insert(tab.to_string(), TabHook { view, navigation }));
    Ok(())
}

fn bind(state: &Rc<RefCell<State>>, download: &WKDownload) {
    let Some(mtm) = MainThreadMarker::new() else { return; };
    let this = DownloadDelegate::alloc(mtm).set_ivars(DownloadIvars { state: Rc::downgrade(state) });
    let delegate: Retained<DownloadDelegate> = unsafe { msg_send![super(this), init] };
    let previous = state.borrow_mut().operation.take();
    if let Some(previous) = previous { unsafe { previous.setDelegate(None); } }
    state.borrow_mut().resuming = false;
    state.borrow_mut().operation = Some(download.retain());
    state.borrow_mut().delegate = Some(delegate.clone());
    unsafe { download.setDelegate(Some(ProtocolObject::from_ref(&*delegate))); }
}

fn adopt(tab: &str, view: &WKWebView, download: &WKDownload, retry: Option<String>) {
    let request = unsafe { download.originalRequest() };
    let method = request.as_ref().and_then(|request| request.HTTPMethod()).map(|method| method.to_string()).unwrap_or_default();
    let url = request.and_then(|request| request.URL()).and_then(|url| url.absoluteString()).map(|url| url.to_string()).unwrap_or_default();
    let source = unsafe { view.URL() }.and_then(|url| url.absoluteString()).map(|url| url.to_string()).unwrap_or_default();
    let state = Rc::new(RefCell::new(State {
        view: view.retain(), operation: None, delegate: None, destination: None,
        snapshot: Snapshot { url: url.clone(), chain: vec![url], state: "progressing".to_string(), ..Default::default() },
        resume_data: None, payload: private_files::root().join(format!("{}.payload", uuid_v4_string())), identity: Value::Null,
        source_complete: false, starting: false, publish_job: None, archive_removal: false, method,
        id: String::new(), limit: None, pausing: false, resuming: false, stopped: false, archived: false, archive_revision: 0, closed: false,
    }));
    bind(&state, download);
    STATES.with(|states| states.borrow_mut().push(Rc::downgrade(&state)));
    if let Err(error) = platform_common::enqueue(tab, &source, Box::new(MacTransfer(state.clone())), retry) {
        state.borrow_mut().closed = true;
        unsafe { download.cancel(None); }
        download_notice(NativeDownloadNotice { tab_id: tab.to_string(), id: None, filename: String::new(), origin: download_origin(&source), outcome: "cancelled".to_string(), message: error, path: None });
    }
}

fn archive(state: &Rc<RefCell<State>>) -> Result<(), String> {
    let current = state.borrow();
    if current.id.is_empty() || current.archived || current.closed || current.archive_removal { return Ok(()); }
    let bytes = current.resume_data.as_ref().map(|bytes| bytes.to_vec()).unwrap_or_default();
    let metadata = json!({ "platform": "macos", "path": current.snapshot.path, "url": current.snapshot.url, "chain": current.snapshot.chain,
        "filename": current.snapshot.filename, "mime": current.snapshot.mime, "received": current.snapshot.received, "total": current.snapshot.total, "etag": current.snapshot.etag, "modified": current.snapshot.modified,
        "payload": current.payload, "identity": current.identity, "complete": current.source_complete, "method": current.method });
    let result = ARCHIVES.with(|archives| archives.borrow_mut().save(&current.id, metadata, bytes));
    drop(current);
    let mut current = state.borrow_mut();
    current.archived = true;
    match result {
        Ok(revision) => { current.archive_revision = revision; Ok(()) },
        Err(error) => { private_files::report_error(&current.id, &error); current.snapshot.error = Some(error.clone()); Err(error) },
    }
}

fn discard_files(state: &Rc<RefCell<State>>) {
    let (id, path) = {
        let mut state = state.borrow_mut();
        if state.archive_removal { return; }
        state.archive_removal = true;
        (state.id.clone(), state.payload.clone())
    };
    if !id.is_empty() { forget_record(&id); }
    if let Err(error) = ARCHIVES.with(|archives| archives.borrow_mut().unlink(&path)) { private_files::report_error(&id, &error); state.borrow_mut().archive_removal = false; }
}

struct MacTransfer(Rc<RefCell<State>>);
impl Transfer for MacTransfer {
    fn snapshot(&mut self) -> Snapshot {
        let mut state = self.0.borrow_mut();
        if !state.snapshot.paused {
            if let Some(operation) = &state.operation {
                let progress = operation.progress();
                let received = progress.completedUnitCount().max(0) as u64;
                let total = progress.totalUnitCount().max(0) as u64;
                state.snapshot.received = received.max(state.snapshot.received);
                state.snapshot.total = total.max(state.snapshot.total);
            }
        }
        if state.limit.is_some_and(|limit| state.snapshot.received > limit as u64) && !state.closed {
            state.snapshot.error = Some(super::super::agent_downloads::agent_download_limit_message(&state.snapshot.filename, state.snapshot.received as i64, state.limit.unwrap_or(0), true));
            state.snapshot.state = "cancelled".to_string(); state.snapshot.terminal = true; state.closed = true;
            let operation = state.operation.clone();
            drop(state);
            if let Some(operation) = operation { unsafe { operation.cancel(None); } }
            discard_files(&self.0);
            return self.0.borrow().snapshot.clone();
        }
        state.snapshot.resumable = !state.closed && !state.stopped && !state.snapshot.terminal && !state.pausing && !state.resuming && state.resume_data.as_ref().is_some_and(|bytes| bytes.length() > 0) && (state.snapshot.paused || state.snapshot.state == "interrupted");
        state.snapshot.pausable = !state.closed && !state.stopped && !state.snapshot.terminal && !state.snapshot.paused && !state.pausing && !state.resuming && !state.source_complete && state.destination.is_none() && state.operation.is_some() && state.method == "GET" && (!state.snapshot.etag.is_empty() || !state.snapshot.modified.is_empty());
        state.snapshot.clone()
    }
    fn configure(&mut self, path: &str, id: &str, limit: Option<i64>, identity: &Value) -> Result<(), String> {
        let mut state = self.0.borrow_mut();
        if !state.id.is_empty() && state.snapshot.path != path { return Err("Browser download resume target changed".to_string()); }
        if state.identity.is_null() { state.identity = identity.clone(); }
        state.snapshot.path = path.to_string(); state.id = id.to_string(); state.limit = limit;
        state.archived = false;
        drop(state);
        archive(&self.0)
    }
    fn start(&mut self) -> Result<(), String> {
        let resumed = { let mut state = self.0.borrow_mut(); state.starting = true; !state.source_complete && state.destination.is_none() && state.resume_data.is_some() };
        if resumed { return resume(&self.0); }
        Ok(())
    }
    fn pause(&mut self) -> bool { self.snapshot().pausable && begin_pause(&self.0) }
    fn resume(&mut self) -> bool {
        if !self.snapshot().resumable { return false; }
        match resume(&self.0) {
            Ok(()) => true,
            Err(error) => { self.0.borrow_mut().snapshot.error = Some(error); false },
        }
    }
    fn cancel(&mut self) -> bool {
        let (operation, handler) = {
            let mut state = self.0.borrow_mut();
            if state.publish_job.is_some() || (state.snapshot.terminal && state.snapshot.state == "completed") { return false; }
            state.closed = true; state.snapshot.terminal = true; state.snapshot.paused = false; state.snapshot.resumable = false; state.snapshot.state = "cancelled".to_string();
            state.resume_data = None;
            (state.operation.clone(), state.destination.take())
        };
        if let Some(handler) = handler { handler.call((std::ptr::null_mut(),)); }
        if let Some(operation) = operation { unsafe { operation.cancel(None); } }
        discard_files(&self.0);
        true
    }
    fn shutdown(&mut self) {
        if self.0.borrow().stopped || self.0.borrow().snapshot.terminal { return; }
        if !self.0.borrow().snapshot.paused && !self.0.borrow().source_complete { begin_pause(&self.0); }
        self.0.borrow_mut().stopped = true;
        if let Err(error) = archive(&self.0) { self.0.borrow_mut().snapshot.error = Some(error); }
    }
    fn finalize(&mut self) { discard_files(&self.0); }
}

fn begin_pause(state: &Rc<RefCell<State>>) -> bool {
    let operation = {
        let mut state = state.borrow_mut();
        if state.closed || state.pausing || state.snapshot.paused || state.source_complete || state.operation.is_none() { return false; }
        state.snapshot.paused = true; state.snapshot.resumable = false; state.pausing = true; state.resume_data = None;
        state.operation.clone()
    };
    let Some(operation) = operation else { return false; };
    let state = state.clone();
    let completion = RcBlock::new(move |bytes: *mut NSData| {
        {
            let mut state = state.borrow_mut();
            state.pausing = false;
            if state.closed { return; }
            state.resume_data = if bytes.is_null() { None } else { unsafe { Retained::retain(bytes) }.filter(|bytes| bytes.length() > 0) };
            state.archived = false;
            state.snapshot.resumable = !state.stopped && state.resume_data.is_some();
            if state.resume_data.is_none() { state.snapshot.state = "interrupted".to_string(); state.snapshot.terminal = true; state.snapshot.paused = false; state.snapshot.error = Some("WKDownload stopped but the server did not provide resumable data".to_string()); }
        }
        if let Err(error) = archive(&state) { state.borrow_mut().snapshot.error = Some(error); }
    });
    unsafe { operation.cancel(Some(&completion)); }
    true
}

fn resume(state: &Rc<RefCell<State>>) -> Result<(), String> {
    let (view, bytes) = {
        let mut state = state.borrow_mut();
        if state.resuming || state.closed || state.stopped { return Err("WKDownload recovery is already pending or closed".to_string()); }
        let bytes = state.resume_data.take().filter(|bytes| bytes.length() > 0).ok_or("WKDownload resume data is unavailable")?;
        state.resuming = true;
        state.snapshot.paused = false; state.snapshot.terminal = false; state.snapshot.state = "progressing".to_string(); state.snapshot.error = None;
        (state.view.clone(), bytes)
    };
    let resumed = state.clone();
    let completion = RcBlock::new(move |download: NonNull<WKDownload>| {
        let download = unsafe { download.as_ref() };
        let closed = { let mut state = resumed.borrow_mut(); state.resuming = false; state.closed || state.stopped };
        if closed { unsafe { download.cancel(None); } } else { bind(&resumed, download); }
    });
    unsafe { view.resumeDownloadFromResumeData_completionHandler(&bytes, &completion); }
    Ok(())
}

pub(super) fn retry_metadata_known(id: &str) -> bool { ARCHIVES.with(|archives| archives.borrow().summary(id).is_some()) }

pub(super) fn retry_mode(id: &str, url: &str) -> Result<&'static str, String> {
    ARCHIVES.with(|archives| {
        let archives = archives.borrow();
        let summary = archives.summary(id).ok_or("WKDownload resume archive is unavailable or still loading")?;
        let metadata = &summary.metadata;
        if metadata["platform"] != "macos" || metadata["url"].as_str().is_none_or(|source| public_download_url(source) != url) || !private_files::valid_payload(&private_files::root(), Path::new(metadata["payload"].as_str().unwrap_or_default())) || !Path::new(metadata["path"].as_str().unwrap_or_default()).is_absolute() { return Err("WKDownload resume archive does not match this record".to_string()); }
        if metadata["complete"] == true && summary.payload_present { return Ok("cached"); }
        if summary.resume_data { return Ok("native"); }
        if metadata["method"] == "GET" && super::super::browser_view::is_allowed_browser_url(url) { return Ok("restart"); }
        Err("WKDownload cannot recreate this POST or blob request without its native resume data or complete payload".to_string())
    })
}

pub(super) struct RetrySession { id: String, tab: String }
impl RetrySession {
    pub fn new(id: &str, tab: Option<&str>) -> Result<Self, String> {
        if !PROFILE.with(|profile| profile.borrow().is_some()) { return Err("Browser profile is unavailable".to_string()); }
        Ok(Self { id: id.to_string(), tab: tab.unwrap_or("native-download-retry-host").to_string() })
    }
}
impl BrowserDownloadSession for RetrySession {
    fn supports_interrupted_downloads(&self) -> bool { false }
    fn createInterruptedDownload(&mut self, options: &InterruptedDownloadOptions) -> bool { options.urlChain.first().is_some_and(|url| self.downloadURL(url)) }
    fn downloadURL(&mut self, url: &str) -> bool {
        if retry_metadata_known(&self.id) { if let Err(error) = retry_mode(&self.id, url) { platform_common::retry_failed(&self.id, &self.tab, url, error); return false; } }
        RETRIES.with(|queue| {
            let mut queue = queue.borrow_mut();
            if queue.len() >= NATIVE_DOWNLOAD_LIMIT || queue.iter().any(|retry| retry.id == self.id) { return false; }
            queue.push_back(Retry { id: self.id.clone(), tab: self.tab.clone(), url: url.to_string(), requested: false, at: Instant::now() }); true
        })
    }
}

fn stop_after_archive_failure(state: &Rc<RefCell<State>>, error: String) {
    let (operation, destination) = {
        let mut current = state.borrow_mut();
        if current.publish_job.is_some() || current.closed || current.snapshot.terminal { return; }
        current.snapshot.error = Some(error); current.snapshot.state = "interrupted".to_string(); current.snapshot.terminal = true; current.snapshot.resumable = false; current.closed = true;
        (current.operation.clone(), current.destination.take())
    };
    if let Some(destination) = destination { destination.call((std::ptr::null_mut(),)); }
    if let Some(operation) = operation { unsafe { operation.cancel(None); } }
}

fn drive(state: &Rc<RefCell<State>>) {
    let id = state.borrow().id.clone();
    if id.is_empty() { return; }
    let revision = match archive(state) { Ok(()) => state.borrow().archive_revision, Err(error) => { stop_after_archive_failure(state, error); return; } };
    let prepared = match ARCHIVES.with(|archives| archives.borrow_mut().saved(&id, revision)) {
        Ok(prepared) => prepared,
        Err(error) => { stop_after_archive_failure(state, error); return; },
    };
    let destination = {
        let mut current = state.borrow_mut();
        if current.starting && prepared && current.archived && !current.closed && !current.snapshot.terminal {
            let path = current.payload.to_string_lossy().to_string();
            current.destination.take().map(|handler| (handler, path))
        } else { None }
    };
    if let Some((handler, path)) = destination { let url = NSURL::fileURLWithPath(&NSString::from_str(&path)); handler.call((&*url as *const NSURL as *mut NSURL,)); }
    let request = {
        let mut current = state.borrow_mut();
        if current.source_complete && current.starting && prepared && !current.closed && !current.snapshot.terminal {
            let key = current.publish_job.get_or_insert_with(|| format!("download-publish:{id}")).clone();
            Some((key, json!({ "operation": "move", "source": current.payload, "target": current.snapshot.path, "expectedTarget": current.identity, "downloadId": id, "downloadPublication": true })))
        } else { None }
    };
    let Some((key, request)) = request else { return; };
    let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let Ok(mut runtime) = runtime.try_borrow_mut() else { return None; };
        if let Some(result) = runtime.files.take(&key) {
            return Some(super::super::native_file_jobs::file_job_value(result).map(|value| { runtime.queue_transaction_ack(&value); value }));
        }
        if !runtime.files.request(&key, request, Duration::from_secs(30), false) { return Some(Err("Browser file publication capacity exceeded".to_string())); }
        None
    });
    if let Some(result) = result {
        let mut current = state.borrow_mut();
        current.publish_job = None;
        current.snapshot.terminal = true;
        match result {
            Ok(value) => { current.snapshot.state = "completed".to_string(); let bytes = value["identity"]["stats"]["size"].as_u64().or_else(|| value["identity"]["stats"]["size"].as_f64().map(|bytes| bytes as u64)).unwrap_or(current.snapshot.received); current.snapshot.received = bytes; current.snapshot.total = bytes; },
            Err(error) => { current.snapshot.state = "interrupted".to_string(); current.snapshot.error = Some(error); },
        }
    }
}

pub(super) fn poll() {
    let states = STATES.with(|states| { let mut states = states.borrow_mut(); states.retain(|state| state.strong_count() != 0); states.iter().filter_map(Weak::upgrade).collect::<Vec<_>>() });
    for state in states { drive(&state); }
    let request = RETRIES.with(|queue| queue.borrow_mut().pop_front());
    let Some(mut retry) = request else { return; };
    if retry.at.elapsed() > Duration::from_secs(60) { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "Browser download retry expired".to_string()); return; }
    if !retry.requested {
        match ARCHIVES.with(|archives| archives.borrow_mut().load(&retry.id)) {
            Ok(()) => { retry.requested = true; RETRIES.with(|queue| queue.borrow_mut().push_back(retry)); },
            Err(error) => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error),
        }
        return;
    }
    let result = ARCHIVES.with(|archives| archives.borrow_mut().take(&retry.id));
    let Some(result) = result else { RETRIES.with(|queue| queue.borrow_mut().push_back(retry)); return; };
    let Some(view) = PROFILE.with(|profile| profile.borrow().clone()) else { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "Browser download profile unavailable".to_string()); return; };
    let mode = match &result { Ok(Some(_)) => match retry_mode(&retry.id, &retry.url) { Ok(mode) => mode, Err(error) => { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error); return; } }, _ => "" };
    match result {
        Ok(Some(archive)) if matches!(mode, "native" | "cached") => {
            let metadata = archive.metadata;
            let state = Rc::new(RefCell::new(State {
                view, operation: None, delegate: None, destination: None,
                snapshot: Snapshot { url: metadata["url"].as_str().unwrap_or(&retry.url).to_string(), chain: vec![retry.url.clone()], mime: metadata["mime"].as_str().unwrap_or_default().to_string(), filename: metadata["filename"].as_str().unwrap_or_default().to_string(),
                    path: metadata["path"].as_str().unwrap_or_default().to_string(), received: metadata["received"].as_u64().unwrap_or(0), total: metadata["total"].as_u64().unwrap_or(0),
                    etag: metadata["etag"].as_str().unwrap_or_default().to_string(), modified: metadata["modified"].as_str().unwrap_or_default().to_string(), state: "progressing".to_string(), ..Default::default() },
                resume_data: (!archive.payload.is_empty()).then(|| NSData::with_bytes(&archive.payload)),
                payload: PathBuf::from(metadata["payload"].as_str().unwrap_or_default()), identity: metadata["identity"].clone(),
                source_complete: mode == "cached", starting: false, publish_job: None, archive_removal: false, method: metadata["method"].as_str().unwrap_or_default().to_string(),
                id: retry.id.clone(), limit: None, pausing: false, resuming: false, stopped: false, archived: true, archive_revision: 0, closed: false,
            }));
            STATES.with(|states| states.borrow_mut().push(Rc::downgrade(&state)));
            state.borrow_mut().snapshot.chain = metadata["chain"].as_array().map(|chain| chain.iter().filter_map(Value::as_str).take(16).map(str::to_string).collect()).unwrap_or_else(|| vec![retry.url.clone()]);
            if let Err(error) = platform_common::enqueue(&retry.tab, &retry.url, Box::new(MacTransfer(state)), Some(retry.id.clone())) { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error); }
        },
        Ok(Some(archive)) if mode == "restart" => {
            let Some(url) = NSURL::URLWithString(&NSString::from_str(archive.metadata["url"].as_str().unwrap_or(&retry.url))) else { platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "Invalid browser download retry URL".to_string()); return; };
            let request = NSURLRequest::requestWithURL(&url);
            let adopted_view = view.clone();
            let completion = RcBlock::new(move |download: NonNull<WKDownload>| adopt(&retry.tab, &adopted_view, unsafe { download.as_ref() }, Some(retry.id.clone())));
            unsafe { view.startDownloadUsingRequest_completionHandler(&request, &completion); }
        },
        Err(error) => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, error),
        _ => platform_common::retry_failed(&retry.id, &retry.tab, &retry.url, "WKDownload resume data for the original request is unavailable".to_string()),
    }
}

pub(super) fn reconcile_archives(keep: std::collections::HashSet<String>) -> Result<bool, String> { ARCHIVES.with(|archives| archives.borrow_mut().reconcile(keep)) }
pub(super) fn retain_archives(keep: &std::collections::HashSet<String>) { ARCHIVES.with(|archives| archives.borrow_mut().retain(keep)); }

pub(super) fn forget_record(id: &str) {
    RETRIES.with(|retries| retries.borrow_mut().retain(|retry| retry.id != id));
    if let Err(error) = ARCHIVES.with(|archives| archives.borrow_mut().remove(id)) { private_files::report_error(id, &error); }
}

pub(super) fn forget_tab(tab: &str) { let hook = TABS.with(|tabs| tabs.borrow_mut().remove(tab)); drop(hook); }
pub(super) fn drain() {
    let states = STATES.with(|states| states.borrow().iter().filter_map(Weak::upgrade).collect::<Vec<_>>());
    let started = Instant::now();
    while states.iter().any(|state| { let state = state.borrow(); state.pausing || state.resuming }) && started.elapsed() < Duration::from_secs(3) {
        objc2_foundation::NSRunLoop::currentRunLoop().runUntilDate(&objc2_foundation::NSDate::dateWithTimeIntervalSinceNow(0.01));
    }
    let publishing = Instant::now();
    while states.iter().any(|state| state.borrow().publish_job.is_some()) && publishing.elapsed() < Duration::from_secs(35) {
        for state in &states { drive(state); }
        std::thread::sleep(Duration::from_millis(5));
    }
    for state in states {
        if let Err(error) = archive(&state) { state.borrow_mut().snapshot.error = Some(error); }
        if state.borrow().pausing || state.borrow().resuming { private_files::report_error(&state.borrow().id, "WKDownload cancellation or recovery callback did not arrive before shutdown; its last durable archive was retained"); }
    }
}

pub(super) fn shutdown() {
    RETRIES.with(|queue| queue.borrow_mut().clear());
    let hooks = TABS.with(|tabs| std::mem::take(&mut *tabs.borrow_mut())); drop(hooks);
    PROFILE.with(|profile| profile.borrow_mut().take());
    ARCHIVES.with(|archives| archives.borrow_mut().shutdown());
}

pub(super) fn choose_folder() -> Result<Option<String>, String> {
    let panel = NSOpenPanel::openPanel(MainThreadMarker::new().ok_or("Native folder dialog requires the main thread")?);
    panel.setCanChooseDirectories(true); panel.setCanChooseFiles(false); panel.setAllowsMultipleSelection(false);
    Ok((panel.runModal() == 1).then(|| panel.URL().and_then(|url| url.path()).map(|path| path.to_string())).flatten())
}
pub(super) fn save_path_dialog(path: &str) -> Result<Option<String>, String> {
    let panel = NSSavePanel::savePanel(MainThreadMarker::new().ok_or("Native save dialog requires the main thread")?);
    panel.setNameFieldStringValue(&NSString::from_str(&data::basename(path)));
    if let Some(parent) = Path::new(path).parent() { panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&parent.to_string_lossy())))); }
    Ok((panel.runModal() == 1).then(|| panel.URL().and_then(|url| url.path()).map(|path| path.to_string())).flatten())
}
pub(super) struct NativeShell;
impl data::BrowserDownloadShell for NativeShell {
    fn openPath(&mut self, path: &str) -> String {
        let opened = unsafe { NSWorkspace::sharedWorkspace().openURL(&NSURL::fileURLWithPath(&NSString::from_str(path))) };
        if opened { String::new() } else { "Native file open failed".to_string() }
    }
    fn showItemInFolder(&mut self, path: &str) {
        let urls = objc2_foundation::NSArray::from_retained_slice(&[NSURL::fileURLWithPath(&NSString::from_str(path))]);
        unsafe { NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls); }
    }
}
pub(super) struct NativeDialogs;
impl data::BrowserDownloadDialogs for NativeDialogs {
    fn showMessageBox(&mut self, options: &data::MessageBoxOptions) -> i64 {
        let Some(mtm) = MainThreadMarker::new() else { return options.cancelId; };
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&options.message)); alert.setInformativeText(&NSString::from_str(&options.detail));
        for label in &options.buttons { alert.addButtonWithTitle(&NSString::from_str(label)); }
        let selected = alert.runModal() - 1000;
        if selected >= 0 && (selected as usize) < options.buttons.len() { selected as i64 } else { options.cancelId }
    }
}
