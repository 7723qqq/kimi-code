use super::*;
use std::rc::Weak;

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub url: String,
    pub chain: Vec<String>,
    pub mime: String,
    pub etag: String,
    pub modified: String,
    pub filename: String,
    pub path: String,
    pub received: u64,
    pub total: u64,
    pub paused: bool,
    pub pausable: bool,
    pub resumable: bool,
    pub terminal: bool,
    pub state: String,
    pub error: Option<String>,
}

pub(super) trait Transfer {
    fn snapshot(&mut self) -> Snapshot;
    fn configure(&mut self, path: &str, id: &str, limit: Option<i64>, identity: &Value) -> Result<(), String>;
    fn start(&mut self) -> Result<(), String>;
    fn pause(&mut self) -> bool;
    fn resume(&mut self) -> bool;
    fn cancel(&mut self) -> bool;
    fn shutdown(&mut self);
    fn finalize(&mut self);
}

struct Owner {
    transfer: RefCell<Box<dyn Transfer>>,
    snapshot: RefCell<Snapshot>,
    id: RefCell<Option<String>>,
    tab: String,
    source: String,
    started: f64,
    sample: Cell<(Instant, u64)>,
    speed: Cell<f64>,
    terminal: Cell<bool>,
    updated: RefCell<Option<Box<dyn FnMut(&str)>>>,
    done: RefCell<Vec<Box<dyn FnOnce(&str)>>>,
}

struct Pending {
    owner: Rc<Owner>,
    created: Instant,
    control: Option<String>,
    retry_id: Option<String>,
    job: String,
    request: Option<Value>,
    admission: Option<DownloadAdmission>,
    retry: Option<data::BrowserDownloadRetry>,
    limit: Option<i64>,
    reservation: Option<Value>,
    accepted: bool,
}

impl Drop for Pending {
    fn drop(&mut self) {
        if self.accepted { return; }
        if self.retry_id.is_some() { self.owner.transfer.borrow_mut().shutdown(); } else { self.owner.transfer.borrow_mut().cancel(); }
        if let Some(value) = self.reservation.take() { discard_reservation(value); }
        let _ = NATIVE_DOWNLOAD_RUNTIME.try_with(|runtime| {
            if let Ok(mut runtime) = runtime.try_borrow_mut() {
                if !runtime.files.cancel_queued(&self.job) && runtime.files.contains(&self.job) { runtime.abandoned_preparations.insert(self.job.clone()); }
                if let Some(id) = &self.retry_id { runtime.store.pending_retries.retain(|retry| &retry.id != id); }
            }
        });
    }
}

struct Cleanup { job: String, request: Value, transaction: Option<Value>, attempts: u8, due: Instant }

thread_local! {
    static PENDING: RefCell<VecDeque<Pending>> = const { RefCell::new(VecDeque::new()) };
    static OWNERS: RefCell<Vec<Weak<Owner>>> = const { RefCell::new(Vec::new()) };
    static CLEANUP: RefCell<VecDeque<Cleanup>> = const { RefCell::new(VecDeque::new()) };
    static FINALIZING: RefCell<VecDeque<(Rc<Owner>, Instant)>> = const { RefCell::new(VecDeque::new()) };
    static POLLING: Cell<bool> = const { Cell::new(false) };
    static RECONCILE_ERROR: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(super) fn retry_failed(id: &str, tab: &str, url: &str, message: String) {
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| { if let Ok(mut runtime) = runtime.try_borrow_mut() { runtime.store.pending_retries.retain(|retry| retry.id != id); } });
    download_notice(NativeDownloadNotice { tab_id: tab.to_string(), id: Some(id.to_string()), filename: String::new(), origin: download_origin(url), outcome: "interrupted".to_string(), message, path: None });
}

pub(super) fn enqueue(tab: &str, source: &str, mut transfer: Box<dyn Transfer>, retry_id: Option<String>) -> Result<(), String> {
    let snapshot = transfer.snapshot();
    if !safe_download_url(&snapshot.url, source) || PENDING.with(|queue| queue.borrow().len() >= NATIVE_DOWNLOAD_LIMIT) {
        if retry_id.is_some() { transfer.shutdown(); } else { transfer.cancel(); }
        return Err("Browser download source or capacity rejected".to_string());
    }
    let received = snapshot.received;
    let owner = Rc::new(Owner {
        transfer: RefCell::new(transfer), snapshot: RefCell::new(snapshot), id: RefCell::new(None), tab: tab.to_string(), source: download_origin(source),
        started: browser_now_ms() as f64 / 1000.0, sample: Cell::new((Instant::now(), received)), speed: Cell::new(0.0), terminal: Cell::new(false), updated: RefCell::new(None), done: RefCell::new(Vec::new()),
    });
    PENDING.with(|queue| queue.borrow_mut().push_back(Pending {
        owner, created: Instant::now(), control: native_download_control_key(tab), retry_id,
        job: format!("download-prepare:{}", uuid_v4_string()), request: None, admission: None, retry: None, limit: None, reservation: None, accepted: false,
    }));
    Ok(())
}

struct Item(Rc<Owner>);
impl DownloadItemHandle for Item {
    fn getURL(&self) -> String { public_download_url(&self.0.snapshot.borrow().url) }
    fn getURLChain(&self) -> Vec<String> { self.0.snapshot.borrow().chain.iter().map(|url| public_download_url(url)).collect() }
    fn getMimeType(&self) -> String { self.0.snapshot.borrow().mime.clone() }
    fn getETag(&self) -> String { self.0.snapshot.borrow().etag.clone() }
    fn getLastModifiedTime(&self) -> String { self.0.snapshot.borrow().modified.clone() }
    fn getFilename(&self) -> String { self.0.snapshot.borrow().filename.clone() }
    fn getSavePath(&self) -> String { self.0.snapshot.borrow().path.clone() }
    fn getStartTime(&self) -> f64 { self.0.started }
    fn getReceivedBytes(&self) -> f64 { self.0.snapshot.borrow().received as f64 }
    fn getTotalBytes(&self) -> f64 { self.0.snapshot.borrow().total as f64 }
    fn getState(&self) -> String { self.0.snapshot.borrow().state.clone() }
    fn isPaused(&self) -> bool { self.0.snapshot.borrow().paused }
    fn getCurrentBytesPerSecond(&self) -> f64 { self.0.speed.get() }
    fn canResume(&self) -> bool { self.0.snapshot.borrow().resumable && !self.0.terminal.get() }
    fn canPause(&self) -> bool { self.0.snapshot.borrow().pausable && !self.0.terminal.get() }
    fn pause(&mut self) -> bool {
        let mut transfer = self.0.transfer.borrow_mut();
        let paused = transfer.pause();
        if paused { self.0.snapshot.replace(transfer.snapshot()); }
        paused
    }
    fn resume(&mut self) -> bool {
        let mut transfer = self.0.transfer.borrow_mut();
        let resumed = transfer.resume();
        if resumed { self.0.snapshot.replace(transfer.snapshot()); }
        resumed
    }
    fn cancel(&mut self) -> bool {
        if self.0.terminal.get() { return false; }
        let cancelled = self.0.transfer.borrow_mut().cancel();
        self.0.snapshot.replace(self.0.transfer.borrow_mut().snapshot());
        cancelled
    }
    fn stop_for_shutdown(&mut self) {
        self.0.transfer.borrow_mut().shutdown();
        let mut snapshot = self.0.transfer.borrow_mut().snapshot();
        if !snapshot.terminal { snapshot.state = "interrupted".to_string(); snapshot.paused = false; }
        let state = snapshot.state.clone();
        self.0.snapshot.replace(snapshot);
        self.0.terminal.set(true);
        let callbacks = std::mem::take(&mut *self.0.done.borrow_mut());
        self.0.updated.borrow_mut().take();
        for callback in callbacks { callback(&state); }
    }
    fn on_updated(&mut self, callback: Box<dyn FnMut(&str)>) { *self.0.updated.borrow_mut() = Some(callback); }
    fn once_done(&mut self, callback: Box<dyn FnOnce(&str)>) { self.0.done.borrow_mut().push(callback); }
}
impl Drop for Owner {
    fn drop(&mut self) { if !self.terminal.get() { self.transfer.get_mut().shutdown(); } }
}

fn prepare(pending: &mut Pending) -> Result<bool, String> {
    if pending.created.elapsed() > NATIVE_DOWNLOAD_PROMPT_TIMEOUT { return Err("Download destination request expired".to_string()); }
    if pending.control.is_some() && native_download_control_key(&pending.owner.tab).is_some_and(|control| Some(control) != pending.control) { return Err("Browser download controller changed".to_string()); }
    if pending.request.is_some() && pending.owner.transfer.borrow_mut().snapshot().terminal { return Err("Native browser download ended during destination preparation".to_string()); }
    if FINALIZING.with(|queue| !queue.borrow().is_empty()) { return Ok(false); }
    if pending.request.is_none() {
        let keep = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow().store.state.downloads.iter().filter(|record| !matches!(record.state.as_str(), "completed" | "cancelled")).map(|record| record.id.clone()).collect());
        if !platform_host::reconcile_archives(keep)? { return Ok(false); }
        let snapshot = pending.owner.transfer.borrow_mut().snapshot();
        if snapshot.terminal { return Err(snapshot.error.unwrap_or_else(|| "Native browser download ended before acceptance".to_string())); }
        if snapshot.filename.is_empty() { return Ok(false); }
        *pending.owner.snapshot.borrow_mut() = snapshot;
        let ready = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
            let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
            if runtime.transaction_recovery_blocked { return Err("Browser download transactions require recovery".to_string()); }
            if runtime.recovering_transactions { return Ok(false); }
            if runtime.directory.borrow().is_none() {
                if !runtime.files.contains("downloads-directory") { return Err("System downloads directory is unavailable".to_string()); }
                return Ok(false);
            }
            let agent = pending.retry_id.is_none() && runtime.attribution.agent_attributed(&pending.owner.tab, browser_now_ms() as f64, pending.control.is_some());
            let location = runtime.store.browser_agent_download_location();
            if agent && !location.custom && location.access == data::BrowserDownloadsAccess::Unknown {
                let directory = runtime.store.downloads_directory();
                if !runtime.files.request("downloads-access", json!({ "operation": "access", "directory": directory }), Duration::from_secs(1), false) { return Err("Browser file worker capacity exceeded".to_string()); }
                return Ok(false);
            }
            Ok(true)
        })?;
        if !ready { return Ok(false); }
        let item = Item(pending.owner.clone());
        let (plan, directory) = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
            let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
            pending.admission = Some(DownloadAdmission::reserve(runtime.store.active_downloads.len(), &runtime.preparing)?);
            pending.retry = pending.retry_id.as_ref().and_then(|id| runtime.store.claim_browser_download_retry_for(&item, false, Some(id)));
            if pending.retry_id.is_some() && pending.retry.is_none() { return Err("Browser download retry expired".to_string()); }
            let agent = pending.retry.is_none() && runtime.attribution.agent_attributed(&pending.owner.tab, browser_now_ms() as f64, pending.control.is_some());
            let preferences = runtime.store.preferences();
            if agent && !preferences.agentControl { return Err("Agent browser downloads are disabled".to_string()); }
            pending.limit = if agent { preferences.agentDownloadLimitBytes.unwrap_or(Some(super::super::agent_downloads::BROWSER_AGENT_DOWNLOAD_LIMIT_DEFAULT)) } else { None };
            let directory = if agent { runtime.store.browser_agent_download_location().path } else { runtime.store.downloads_directory() };
            let plan = plan_will_download(&DownloadFacts { url: item.getURL(), url_chain: item.getURLChain(), filename: item.getFilename(), total_bytes: item.getTotalBytes() as i64, save_path: item.getSavePath() }, runtime.visible.contains(&pending.owner.tab), Some(&pending.owner.tab), pending.control.is_some(), pending.retry.as_ref(), &DownloadPreferences { ask_where_to_save: preferences.askWhereToSave, agent_download_limit_bytes: preferences.agentDownloadLimitBytes }, None, &directory, agent);
            Ok((plan, directory))
        })?;
        if plan.prevented { return Err(super::super::agent_downloads::agent_download_limit_message(&item.getFilename(), item.getTotalBytes() as i64, pending.limit.unwrap_or(0), false)); }
        pending.request = Some(if let Some(path) = plan.save_path { json!({ "operation": "destination", "path": path }) }
            else if let Some((_, path)) = plan.save_dialog { json!({ "operation": "destination", "path": platform_host::save_path_dialog(&path)?.ok_or("Browser download cancelled")? }) }
            else { json!({ "operation": "reserve", "directory": directory, "filename": item.getFilename() }) });
    }
    let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.try_borrow_mut().map_err(|_| "Browser download dialog is active".to_string())?;
        if let Some(result) = runtime.files.take(&pending.job) { return super::super::native_file_jobs::file_job_value(result).map(Some); }
        if !runtime.files.request(&pending.job, pending.request.as_ref().unwrap().clone(), Duration::from_secs(3), false) { return Err("Browser file worker capacity exceeded".to_string()); }
        Ok(None)
    })?;
    let Some(result) = result else { return Ok(false); };
    if result.get("identity").is_some() { pending.reservation = Some(result.clone()); }
    let path = native_download_destination(result["path"].as_str().ok_or("Browser download destination missing")?)?;
    pending.owner.snapshot.borrow_mut().path = path.clone();
    let id = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.borrow_mut();
        let id = runtime.store.track_browser_download(Box::new(Item(pending.owner.clone())), pending.retry.as_ref().map(|retry| retry.id.as_str()));
        if let Err(error) = runtime.store.persist_download_transaction() { runtime.store.handle_download_event(&id, data::BrowserDownloadEvent::Done { state: "interrupted".to_string() }); return Err(error); }
        Ok(id)
    })?;
    *pending.owner.id.borrow_mut() = Some(id.clone());
    let identity = result.get("identity").or_else(|| result.get("targetIdentity")).cloned().unwrap_or(Value::Null);
    let configured = pending.owner.transfer.borrow_mut().configure(&path, &id, pending.limit, &identity);
    let started = configured.and_then(|_| pending.owner.transfer.borrow_mut().start());
    if let Err(error) = started {
        NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().store.handle_download_event(&id, data::BrowserDownloadEvent::Done { state: "interrupted".to_string() }));
        return Err(error);
    }
    OWNERS.with(|owners| owners.borrow_mut().push(Rc::downgrade(&pending.owner)));
    if let Some(reservation) = pending.reservation.take() { NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().queue_transaction_ack(&reservation)); }
    pending.accepted = true;
    pending.admission.take();
    Ok(true)
}

pub(super) fn discard_reservation(value: Value) {
    if value.get("identity").is_none() { return; }
    CLEANUP.with(|queue| queue.borrow_mut().push_back(Cleanup {
        job: format!("download-cleanup:{}", uuid_v4_string()), request: json!({ "operation": "cleanup", "path": value["path"], "identity": value["identity"], "emptyOnly": true }),
        transaction: Some(value), attempts: 0, due: Instant::now(),
    }));
}

pub(super) fn poll() {
    if POLLING.replace(true) { return; }
    struct Guard;
    impl Drop for Guard { fn drop(&mut self) { POLLING.set(false); } }
    let _guard = Guard;
    if NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow().closing) { return; }
    flush_finalizing(false);
    let keep = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| { let runtime = runtime.borrow(); (!runtime.recovering_transactions).then(|| runtime.store.state.downloads.iter().filter(|record| !matches!(record.state.as_str(), "completed" | "cancelled")).map(|record| record.id.clone()).collect()) });
    if let Some(keep) = keep {
        let error = platform_host::reconcile_archives(keep).err();
        RECONCILE_ERROR.with(|previous| {
            if error != *previous.borrow() { if let Some(error) = &error { private_files::report_error("", error); } *previous.borrow_mut() = error; }
        });
    }
    platform_host::poll();
    let pending = PENDING.with(|queue| queue.borrow_mut().pop_front());
    if let Some(mut pending) = pending {
        match prepare(&mut pending) {
            Ok(false) => PENDING.with(|queue| queue.borrow_mut().push_back(pending)),
            Ok(true) => {},
            Err(error) => download_notice(NativeDownloadNotice { tab_id: pending.owner.tab.clone(), id: pending.retry_id.clone(), filename: pending.owner.snapshot.borrow().filename.clone(), origin: pending.owner.source.clone(), outcome: "cancelled".to_string(), message: error, path: None }),
        }
    }
    let owners = OWNERS.with(|owners| { let mut owners = owners.borrow_mut(); owners.retain(|owner| owner.strong_count() != 0); owners.iter().filter_map(Weak::upgrade).collect::<Vec<_>>() });
    for owner in owners {
        if owner.terminal.get() { continue; }
        let mut snapshot = owner.transfer.borrow_mut().snapshot();
        if snapshot.path.is_empty() { snapshot.path = owner.snapshot.borrow().path.clone(); }
        let (at, bytes) = owner.sample.get();
        if at.elapsed() >= Duration::from_millis(200) { owner.speed.set(snapshot.received.saturating_sub(bytes) as f64 / at.elapsed().as_secs_f64()); owner.sample.set((Instant::now(), snapshot.received)); }
        let state = snapshot.state.clone();
        let terminal = snapshot.terminal;
        if !terminal && snapshot.error != owner.snapshot.borrow().error {
            if let Some(error) = &snapshot.error { download_notice(NativeDownloadNotice { tab_id: owner.tab.clone(), id: owner.id.borrow().clone(), filename: snapshot.filename.clone(), origin: owner.source.clone(), outcome: "interrupted".to_string(), message: error.clone(), path: None }); }
        }
        *owner.snapshot.borrow_mut() = snapshot.clone();
        if terminal {
            owner.terminal.set(true);
            let callbacks = std::mem::take(&mut *owner.done.borrow_mut());
            for callback in callbacks { callback(&state); }
            finalize_owner(owner.clone());
            download_notice(NativeDownloadNotice { tab_id: owner.tab.clone(), id: owner.id.borrow().clone(), filename: snapshot.filename, origin: owner.source.clone(), outcome: if state == "completed" { "saved".to_string() } else { state }, message: snapshot.error.unwrap_or_default(), path: (snapshot.state == "completed").then_some(snapshot.path) });
        } else if let Some(callback) = owner.updated.borrow_mut().as_mut() { callback(&state); }
    }
    poll_cleanup();
}

fn finalize_owner(owner: Rc<Owner>) {
    let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
        let mut runtime = runtime.borrow_mut();
        runtime.store.drain_download_events();
        runtime.store.persist_download_transaction().map(|_| runtime.store.state.downloads.iter().map(|record| record.id.clone()).collect())
    });
    match result {
        Ok(keep) => { platform_host::retain_archives(&keep); if matches!(owner.snapshot.borrow().state.as_str(), "completed" | "cancelled") { owner.transfer.borrow_mut().finalize(); } },
        Err(error) => {
            download_notice(NativeDownloadNotice { tab_id: owner.tab.clone(), id: owner.id.borrow().clone(), filename: owner.snapshot.borrow().filename.clone(), origin: owner.source.clone(), outcome: String::new(), message: error, path: None });
            FINALIZING.with(|queue| queue.borrow_mut().push_back((owner, Instant::now() + Duration::from_secs(1))));
        },
    }
}

fn flush_finalizing(force: bool) {
    let pending = FINALIZING.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
    for (owner, due) in pending {
        if force || due <= Instant::now() { finalize_owner(owner); } else { FINALIZING.with(|queue| queue.borrow_mut().push_back((owner, due))); }
    }
}

fn poll_cleanup() {
    let count = CLEANUP.with(|queue| queue.borrow().len());
    for _ in 0..count {
        let Some(mut cleanup) = CLEANUP.with(|queue| queue.borrow_mut().pop_front()) else { break; };
        let result = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| {
            let mut runtime = runtime.borrow_mut();
            if let Some(result) = runtime.files.take(&cleanup.job) { return Some(super::super::native_file_jobs::file_job_value(result)); }
            if cleanup.due <= Instant::now() && !runtime.files.request(&cleanup.job, cleanup.request.clone(), Duration::from_secs(2), false) { return Some(Err("Browser download cleanup worker capacity exceeded; recovery journal retained".to_string())); }
            None
        });
        match result {
            Some(Ok(_)) => { if let Some(value) = cleanup.transaction { NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().queue_transaction_ack(&value)); } },
            Some(Err(error)) if cleanup.attempts >= 2 => download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cancelled".to_string(), message: error, path: cleanup.request["path"].as_str().map(str::to_string) }),
            Some(Err(_)) => { cleanup.attempts += 1; cleanup.due = Instant::now() + Duration::from_millis(500); CLEANUP.with(|queue| queue.borrow_mut().push_back(cleanup)); },
            None => CLEANUP.with(|queue| queue.borrow_mut().push_back(cleanup)),
        }
    }
}

pub(super) fn forget_tab(tab: &str) {
    let removed = PENDING.with(|queue| { let mut queue = queue.borrow_mut(); let (removed, retained): (VecDeque<_>, VecDeque<_>) = queue.drain(..).partition(|pending| pending.owner.tab == tab); *queue = retained; removed });
    drop(removed);
    platform_host::forget_tab(tab);
}

pub(super) fn shutdown() {
    let pending = PENDING.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
    drop(pending);
    let owners = OWNERS.with(|owners| owners.borrow_mut().drain(..).filter_map(|owner| owner.upgrade()).filter(|owner| !owner.terminal.get()).collect::<Vec<_>>());
    for owner in &owners { if !owner.terminal.get() { owner.transfer.borrow_mut().shutdown(); } }
    platform_host::drain();
    NATIVE_DOWNLOAD_RUNTIME.with(|runtime| runtime.borrow_mut().store.stop_browser_downloads());
    flush_finalizing(true);
    for owner in owners { finalize_owner(owner); }
    platform_host::shutdown();
    let started = Instant::now();
    loop {
        let abandoned = NATIVE_DOWNLOAD_RUNTIME.with(|runtime| { let mut runtime = runtime.borrow_mut(); runtime.poll(); !runtime.abandoned_preparations.is_empty() });
        poll_cleanup();
        if !abandoned && CLEANUP.with(|queue| queue.borrow().is_empty()) { break; }
        if started.elapsed() >= Duration::from_secs(8) { download_notice(NativeDownloadNotice { tab_id: String::new(), id: None, filename: String::new(), origin: String::new(), outcome: "cleanup-failed".to_string(), message: "Native download cleanup retained its recovery journal at shutdown".to_string(), path: None }); break; }
        std::thread::sleep(Duration::from_millis(5));
    }
}
