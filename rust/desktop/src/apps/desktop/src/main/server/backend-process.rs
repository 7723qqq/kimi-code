//! Backend command dispatcher: the UI backend thread that executes UiCmd
//! against the daemon API (ported from the retired main/api/backend.ts into
//! apps/desktop/src/main/server/backend-process.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::conversation;
use crate::formatTokens;
use crate::i18n;
use crate::promptId;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};

pub fn backend_executable(is_packaged: bool, is_windows: bool, app_path: &Path) -> (String, Vec<String>, PathBuf) {
    if is_packaged {
        let name = if is_windows {
            "kimi-desktop-backend.exe"
        } else {
            "kimi-desktop-backend"
        };
        let cmd = app_path.join("backend").join(name);
        return (cmd.to_string_lossy().to_string(), Vec::new(), app_path.to_path_buf());
    }
    let entry = app_path.join("src").join("backend").join("entry.ts");
    let bin = std::env::var("KIMI_BUN_BINARY").unwrap_or_else(|_| "bun".to_string());
    (bin, vec![entry.to_string_lossy().to_string()], app_path.to_path_buf())
}

fn descendant_pids_of(root_pid: u32, timeout: Duration) -> Vec<u32> {
    let mut cmd = std::process::Command::new("/bin/ps");
    cmd.args(["-axo", "pid=,ppid=,stat=,rss=,ucomm="]);
    let Ok((true, text, _)) = run_command_capped(cmd, timeout, 1024 * 1024) else {
        return Vec::new();
    };
    let entries = crate::apps::desktop::src::main::terminal::processes::parse_unix_process_memory(&text);
    let mut children: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for entry in &entries {
        children.entry(entry.ppid).or_default().push(entry.pid);
    }
    let mut result = Vec::new();
    let mut visited = std::collections::HashSet::from([root_pid]);
    let mut queue = children.remove(&root_pid).unwrap_or_default();
    let mut idx = 0;
    while idx < queue.len() {
        let pid = queue[idx];
        idx += 1;
        if !visited.insert(pid) {
            continue;
        }
        result.push(pid);
        if let Some(kids) = children.remove(&pid) {
            queue.extend(kids);
        }
    }
    result
}

fn kill_process_tree_sync(pid: u32) -> bool {
    kill_process_tree_until(pid, std::time::Instant::now() + Duration::from_millis(TASKKILL_TIMEOUT_MS))
}

fn kill_process_tree_until(pid: u32, deadline: std::time::Instant) -> bool {
    if pid == 0 || std::time::Instant::now() >= deadline { return false; }
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("taskkill");
        command.args(["/T", "/F", "/PID", &pid.to_string()]);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        let descendants = descendant_pids_of(pid, remaining / 2);
        let mut command = Command::new("kill");
        command.arg("-9").args(descendants.iter().rev().map(u32::to_string)).arg(pid.to_string());
        command
    };
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut cleanup) = command.spawn() else { return false; };
    match wait_backend_exit(&mut cleanup, deadline.saturating_duration_since(std::time::Instant::now())) {
        Ok(true) => cleanup.wait().is_ok_and(|status| status.success()),
        _ => { let _ = cleanup.kill(); let _ = cleanup.wait(); false }
    }
}

#[derive(Default)]
struct BackendRunControl {
    stopping: AtomicBool,
    requests: HttpCancellation,
    failure: Arc<std::sync::Mutex<Option<String>>>,
    child: std::sync::Mutex<Option<Arc<std::sync::Mutex<Child>>>>,
    child_stop_started: AtomicBool,
    child_stop_thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    shutdown_deadline: std::sync::Mutex<Option<std::time::Instant>>,
    readers: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
}

impl BackendRunControl {
    fn shutdown_deadline(&self) -> std::time::Instant {
        *self.shutdown_deadline.lock().unwrap_or_else(|error| error.into_inner())
            .get_or_insert_with(|| std::time::Instant::now() + Duration::from_millis(ENGINE_STOP_TIMEOUT_MS + EXIT_TIMEOUT_MS + TASKKILL_TIMEOUT_MS))
    }

    fn track_reader(&self, reader: std::thread::JoinHandle<()>) {
        let mut readers = self.readers.lock().unwrap_or_else(|error| error.into_inner());
        let mut live = Vec::new();
        for previous in readers.drain(..) {
            if previous.is_finished() { let _ = previous.join(); }
            else { live.push(previous); }
        }
        live.push(reader);
        *readers = live;
    }

    fn begin_owned_shutdown(&self) {
        let mut thread_slot = self.child_stop_thread.lock().unwrap_or_else(|error| error.into_inner());
        let child = self.child.lock().unwrap_or_else(|error| error.into_inner()).clone();
        let Some(child) = child else { return; };
        if self.child_stop_started.swap(true, Ordering::SeqCst) { return; }
        let failure = self.failure.clone();
        let deadline = self.shutdown_deadline();
        let thread = std::thread::spawn(move || {
            let mut child = child.lock().unwrap_or_else(|error| error.into_inner());
            if let Err(error) = stop_backend_child_until(&mut child, deadline) {
                *failure.lock().unwrap_or_else(|error| error.into_inner()) = Some(error);
            }
        });
        *thread_slot = Some(thread);
    }

    fn finish_owned_shutdown(&self) {
        let deadline = self.shutdown_deadline();
        self.begin_owned_shutdown();
        let mut task = self.child_stop_thread.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(thread) = task.as_ref() {
            while !thread.is_finished() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(10)); }
            if thread.is_finished() {
                if task.take().is_some_and(|thread| thread.join().is_err()) {
                    *self.failure.lock().unwrap_or_else(|error| error.into_inner()) = Some("backend child shutdown task panicked".into());
                }
            } else {
                *self.failure.lock().unwrap_or_else(|error| error.into_inner()) = Some("backend child shutdown exceeded its deadline".into());
            }
        }
        drop(task);
        let readers = std::mem::take(&mut *self.readers.lock().unwrap_or_else(|error| error.into_inner()));
        for reader in readers {
            while !reader.is_finished() && std::time::Instant::now() < deadline { std::thread::sleep(Duration::from_millis(10)); }
            if reader.is_finished() { let _ = reader.join(); }
            else {
                self.readers.lock().unwrap_or_else(|error| error.into_inner()).push(reader);
                *self.failure.lock().unwrap_or_else(|error| error.into_inner()) = Some("backend stdout did not close during shutdown".into());
            }
        }
    }
}

struct BackendThreadGuard(Arc<BackendRunControl>);

impl Drop for BackendThreadGuard {
    fn drop(&mut self) {
        self.0.stopping.store(true, Ordering::SeqCst);
        self.0.requests.cancel();
        self.0.finish_owned_shutdown();
    }
}

pub struct DesktopBackendProcessHandle {
    control: Arc<BackendRunControl>,
    thread: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl DesktopBackendProcessHandle {
    pub fn request_stop(&self) {
        self.control.shutdown_deadline();
        self.control.stopping.store(true, Ordering::SeqCst);
        self.control.requests.cancel();
        self.control.begin_owned_shutdown();
    }

    pub fn close(&self) -> Result<(), String> {
        self.request_stop();
        let mut thread = self.thread.lock().unwrap_or_else(|error| error.into_inner());
        let Some(handle) = thread.as_ref() else { return self.shutdown_result(); };
        let deadline = self.control.shutdown_deadline() + Duration::from_millis(1000);
        while !handle.is_finished() {
            if std::time::Instant::now() >= deadline { return Err("desktop backend shutdown exceeded its deadline".into()); }
            std::thread::sleep(Duration::from_millis(10));
        }
        thread.take().unwrap().join().map_err(|_| "desktop backend dispatcher panicked during shutdown".to_string())?;
        self.shutdown_result()
    }

    fn shutdown_result(&self) -> Result<(), String> {
        match self.control.failure.lock().unwrap_or_else(|error| error.into_inner()).clone() {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

fn desktop_backends() -> &'static std::sync::Mutex<Vec<Arc<DesktopBackendProcessHandle>>> {
    static BACKENDS: std::sync::OnceLock<std::sync::Mutex<Vec<Arc<DesktopBackendProcessHandle>>>> = std::sync::OnceLock::new();
    BACKENDS.get_or_init(Default::default)
}

pub fn shutdown_desktop_backends() -> Result<(), String> {
    let backends = std::mem::take(&mut *desktop_backends().lock().unwrap_or_else(|error| error.into_inner()));
    for backend in &backends { backend.request_stop(); }
    let mut failures = Vec::new();
    for backend in backends {
        if let Err(error) = backend.close() {
            failures.push(error);
            desktop_backends().lock().unwrap_or_else(|error| error.into_inner()).push(backend);
        }
    }
    if failures.is_empty() { Ok(()) } else { Err(failures.join("; ")) }
}

fn backend_process_handle(run: impl FnOnce(Arc<BackendRunControl>) + Send + 'static) -> Arc<DesktopBackendProcessHandle> {
    let control = Arc::new(BackendRunControl::default());
    let worker_control = control.clone();
    let thread = std::thread::spawn(move || {
        let _shutdown = BackendThreadGuard(worker_control.clone());
        run(worker_control);
    });
    Arc::new(DesktopBackendProcessHandle { control, thread: std::sync::Mutex::new(Some(thread)) })
}

pub fn start_desktop_backend_process(cmd_rx: Receiver<UiCmd>, tx: Sender<BackendMsg>) -> Arc<DesktopBackendProcessHandle> {
    let handle = backend_process_handle(move |control| backend_thread_controlled(cmd_rx, tx, control));
    desktop_backends().lock().unwrap_or_else(|error| error.into_inner()).push(handle.clone());
    handle
}

fn validate_command_attachments(http: &Http, command: &UiCmd) -> Result<(), String> {
    let (session_id, files) = match command {
        UiCmd::SendPrompt(session_id, _, files, ..)
        | UiCmd::SteerNow(session_id, _, files, ..)
        | UiCmd::GoalAndPrompt(session_id, _, files, ..)
        | UiCmd::UndoTurn(session_id, _, _, files) => (session_id, files),
        UiCmd::FlushLocalQueued(_, session_id, _, files, ..)
        | UiCmd::SideChatSend(session_id, _, _, files, ..) => (session_id, files),
        UiCmd::OccupiedConfirm(OccupiedRetry::Prompt { id, attachments, .. }, _)
        | UiCmd::OccupiedConfirm(OccupiedRetry::Undo { id, attachments, .. }, _) => (id, attachments),
        _ => return Ok(()),
    };
    validate_attachment_owners(http, session_id, files)
}

#[derive(Default)]
struct PromptOptimizeWorker {
    active: Option<PromptOptimizeJob>,
    pending: Option<UiCmd>,
    last_seq: u64,
}

struct PromptOptimizeJob {
    session_id: String,
    seq: u64,
    cancellation: crate::packages::app_core::src::api::daemon::http::HttpCancellation,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl PromptOptimizeWorker {
    fn cancel(&mut self) {
        if let Some(job) = self.active.as_ref() {
            job.cancellation.cancel();
        }
        if let Some(UiCmd::OptimizePrompt { cancellation, .. }) = self.pending.take() {
            cancellation.cancel();
        }
    }

    fn reap(&mut self, http: &Http, tx: &Sender<BackendMsg>) {
        if let Some(job) = self.active.as_mut() {
            if job.thread.as_ref().is_some_and(|thread| thread.is_finished()) {
                if let Some(thread) = job.thread.take() {
                    let _ = thread.join();
                }
            }
        }
        if self.active.as_ref().is_none_or(|job| job.thread.is_none()) {
            if let Some(command) = self.pending.take() {
                self.start(command, http, tx);
            }
        }
    }

    fn invalidate_for_command(&mut self, command: &UiCmd) {
        let session_id = match self.pending.as_ref() {
            Some(UiCmd::OptimizePrompt { session_id, .. }) => session_id,
            _ => match self.active.as_ref() {
                Some(job) => &job.session_id,
                None => return,
            },
        };
        let invalidate = match command {
            UiCmd::OpenSession(id) => id != session_id,
            UiCmd::NewSession(..)
            | UiCmd::NewSessionIn(..)
            | UiCmd::NewSessionWithText(..)
            | UiCmd::NewSessionWithSkill(..)
            | UiCmd::SwitchManagedWorkspace(..) => true,
            UiCmd::DeleteSession(id, ..) | UiCmd::ArchiveSession(id) => id == session_id,
            UiCmd::ArchiveSessions(ids) => ids.contains(session_id),
            _ => false,
        };
        if invalidate {
            self.cancel();
        }
    }

    fn handle_command(&mut self, command: UiCmd, http: &Http, tx: &Sender<BackendMsg>) {
        match command {
            UiCmd::CancelOptimizePrompt(session_id, seq) => {
                if let Some(job) = self.active.as_ref().filter(|job| job.seq == seq && job.session_id == session_id) {
                    job.cancellation.cancel();
                }
                if matches!(self.pending.as_ref(), Some(UiCmd::OptimizePrompt { session_id: pending_id, seq: pending_seq, .. }) if pending_id == &session_id && *pending_seq == seq) {
                    if let Some(UiCmd::OptimizePrompt { cancellation, .. }) = self.pending.take() {
                        cancellation.cancel();
                    }
                }
            }
            command @ UiCmd::OptimizePrompt { .. } => {
                let UiCmd::OptimizePrompt { seq, cancellation, .. } = &command else { unreachable!(); };
                if *seq <= self.last_seq || cancellation.is_cancelled() {
                    return;
                }
                self.last_seq = *seq;
                self.cancel();
                self.pending = Some(command);
            }
            _ => unreachable!("prompt optimizer received an unrelated command"),
        }
        self.reap(http, tx);
    }

    fn start(&mut self, command: UiCmd, http: &Http, tx: &Sender<BackendMsg>) {
        match command {
            UiCmd::OptimizePrompt { session_id, seq, text, recent_turns, timeout_ms, cancellation } => {
                if cancellation.is_cancelled() {
                    return;
                }
                let worker_http = http.clone();
                let worker_tx = tx.clone();
                let worker_session = session_id.clone();
                let worker_cancellation = cancellation.clone();
                let thread = std::thread::Builder::new().name("prompt-optimize".into()).spawn(move || {
                    let result = (|| {
                        let config = worker_http.request_timeout_cancellable(
                            "GET", "/api/v1/config", None, 40, &worker_cancellation,
                        )?;
                        let optimizer = config.get("prompt_optimizer");
                        let configured_timeout = optimizer
                            .and_then(|value| value.get("timeout_ms"))
                            .and_then(Value::as_u64);
                        let effort = optimizer
                            .and_then(|value| value.get("effort"))
                            .and_then(Value::as_str);
                        crate::packages::app_core::src::api::daemon::client::optimize_prompt(
                            &worker_http,
                            &worker_session,
                            &text,
                            if recent_turns.is_empty() { None } else { Some(recent_turns.as_slice()) },
                            timeout_ms.or(configured_timeout),
                            effort,
                            Some(&worker_cancellation),
                        )
                    })();
                    if worker_cancellation.is_cancelled() {
                        return;
                    }
                    let message = match result {
                        Ok(text) => BackendMsg::OptimizedPrompt(seq, worker_session, text),
                        Err(error) => BackendMsg::OptimizeFailed(
                            seq,
                            worker_session,
                            t(initial_locale(), "commands.optimize.failed").replace("{message}", &error),
                        ),
                    };
                    let _ = worker_tx.send(message);
                });
                match thread {
                    Ok(thread) => {
                        self.active = Some(PromptOptimizeJob {
                            session_id,
                            seq,
                            cancellation,
                            thread: Some(thread),
                        });
                    }
                    Err(error) => {
                        let _ = tx.send(BackendMsg::OptimizeFailed(
                            seq,
                            session_id,
                            t(initial_locale(), "commands.optimize.failed").replace("{message}", &error.to_string()),
                        ));
                    }
                }
            }
            _ => unreachable!("prompt optimizer received an unrelated command"),
        }
    }
}

impl Drop for PromptOptimizeWorker {
    fn drop(&mut self) {
        self.cancel();
        if let Some(mut job) = self.active.take() {
            if let Some(thread) = job.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

fn navigate_created_session(
    http: &Http,
    current: &mut Option<String>,
    generation: &Arc<AtomicU64>,
    tx: &SessionBackendSender,
    navigation: Option<&SessionNavigationRequest>,
    session_id: &str,
) -> bool {
    let mut apply = || {
        *current = Some(session_id.to_string());
        spawn_ws_for(http, generation, session_id, &tx.raw());
        let message = BackendMsg::Created(session_id.to_string());
        if let Some(navigation) = navigation {
            let mut owner = navigation.owner.clone();
            owner.session_id = session_id.to_string();
            owner.agent_id = "main".into();
            let _ = tx.raw().send(BackendMsg::Session(owner, Box::new(message)));
        } else {
            let _ = tx.raw().send(message);
        }
    };
    match navigation {
        Some(navigation) => navigation.commit(apply).is_some(),
        None => { apply(); true }
    }
}

fn submit_owned_interaction(http: &Http, tx: &SessionBackendSender, interaction_id: String, body: Value, failure_prefix: &str) {
    let mut owner = tx.owner().cloned().unwrap_or_else(|| SessionMessageOwner::new("", ""));
    owner.agent_id.clear();
    let session_id = owner.session_id.clone();
    let is_fixture = cfg!(debug_assertions) && interaction_id.starts_with("fixture-");
    let feedback = body.get("feedback").and_then(Value::as_str).map(str::to_string);
    let result = if session_id.is_empty() {
        Err("interaction submission requires its captured session owner".to_string())
    } else if is_fixture {
        Ok(())
    } else {
        http.request("POST", &format!("/api/v1/sessions/{}/interactions/{}", url_escape_segment(&session_id), url_escape_segment(&interaction_id)), Some(body))
            .map(|_| ()).or_else(|error| if is_already_resolved_error(&error) { Ok(()) } else { Err(error) })
    };
    let result = result.map_err(|error| format!("{failure_prefix}: {error}"));
    let succeeded = result.is_ok();
    let tx = SessionBackendSender::new(tx.raw(), Some(owner));
    let _ = tx.send(BackendMsg::InteractionSettled(InteractionSubmissionReply { interaction_id, result, feedback }));
    if succeeded && !is_fixture { spawn_poll_until_settled(http, &session_id, &tx); }
}

pub fn backend_thread(cmd_rx: Receiver<UiCmd>, tx: Sender<BackendMsg>) {
    backend_thread_controlled(cmd_rx, tx, Arc::new(BackendRunControl::default()));
}

fn backend_thread_controlled(cmd_rx: Receiver<UiCmd>, tx: Sender<BackendMsg>, control: Arc<BackendRunControl>) {
    let _shutdown = BackendThreadGuard(control.clone());
    start_update_checks(tx.clone());
    let (http, child) = match external_server_connect() {
        Some(Ok(http)) => (http, None),
        Some(Err(e)) => {
            let _ = tx.send(BackendMsg::Failed(e));
            return;
        }
        None => match spawn_backend_controlled(Some(&control)) {
            Ok((http, spawned)) => {
                http.attach_lifecycle(control.requests.clone());
                let session_http = http.clone();
                std::thread::spawn(move || continue_pending_sessions(session_http));
                (http, Some(spawned))
            }
            Err(e) => {
                let _ = tx.send(BackendMsg::Failed(e));
                return;
            }
        },
    };
    backend_thread_connected_controlled(cmd_rx, tx, http, child, control);
}

fn backend_thread_connected(cmd_rx: Receiver<UiCmd>, tx: Sender<BackendMsg>, http: Http, child: Option<Child>) {
    backend_thread_connected_controlled(cmd_rx, tx, http, child, Arc::new(BackendRunControl::default()));
}

fn backend_thread_connected_controlled(
    cmd_rx: Receiver<UiCmd>,
    tx: Sender<BackendMsg>,
    http: Http,
    child: Option<Child>,
    control: Arc<BackendRunControl>,
) {
    let _shutdown = BackendThreadGuard(control.clone());
    *control.child.lock().unwrap_or_else(|error| error.into_inner()) = child.map(|child| Arc::new(std::sync::Mutex::new(child)));
    if control.stopping.load(Ordering::SeqCst) { control.begin_owned_shutdown(); }
    http.attach_lifecycle(control.requests.clone());
    let _renderer_connection = crate::apps::desktop::src::renderer::lib::daemonConnection::DesktopDaemonConnection::attach(&http);
    let _control_ws = WsControlWorker::start(http.clone(), tx.clone());
    let _ = tx.send(BackendMsg::Ready(http.addr.clone()));
    send_sessions(&http, &tx);
    if let Ok(meta) = http.request("GET", "/api/v1/meta", None) {
        let apps: Vec<String> = meta
            .get("open_in_apps")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let _ = tx.send(BackendMsg::OpenApps(apps));
        let _ = tx.send(BackendMsg::MetaInfo(meta));
    }
    if let Ok(data) = http.request("GET", "/api/v1/models", None) {
        let models: Vec<ModelInfo> = data
            .get("items")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(ModelInfo::from_api_value)
                    .collect()
            })
            .unwrap_or_default();
        let _ = tx.send(BackendMsg::Models(models));
    }
    let mut current: Option<String> = None;
    let ws_generation = Arc::new(AtomicU64::new(0));
    let mut side_generations: std::collections::HashMap<String, Arc<AtomicU64>> =
        std::collections::HashMap::new();
    let super_generation = Arc::new(AtomicU64::new(0));
    let mut task_watches: std::collections::HashMap<(String, String, String), Arc<AtomicBool>> =
        std::collections::HashMap::new();
    let mut prompt_optimizer = PromptOptimizeWorker::default();
    let mut last_refresh = std::time::Instant::now();
    loop {
        if control.stopping.load(Ordering::SeqCst) { break; }
        prompt_optimizer.reap(&http, &tx);
        if last_refresh.elapsed() >= Duration::from_secs(15) {
            send_sessions(&http, &tx);
            last_refresh = std::time::Instant::now();
        }
        let cmd = match cmd_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(cmd) => cmd,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                break;
            }
        };
        let (navigation, owner, cmd) = cmd.into_owned_command();
        if matches!(&cmd, UiCmd::OpenSession(_) | UiCmd::ClearSession)
            && navigation.as_ref().is_some_and(|request| !request.owner.is_live()) { continue; }
        prompt_optimizer.invalidate_for_command(&cmd);
        let owner = owner.or_else(|| navigation.as_ref().map(|request| request.owner.clone()))
            .or_else(|| cmd.message_owner(current.as_deref()));
        let tx = SessionBackendSender::new(tx.clone(), owner);
        if let Err(error) = validate_command_attachments(&http, &cmd) {
            let message = match &cmd {
                UiCmd::FlushLocalQueued(entry, session, ..) => BackendMsg::LocalQueueFlushSettled(entry.clone(), session.clone(), false, error, false),
                UiCmd::SideChatSend(..) => BackendMsg::SideStatus(error),
                _ => BackendMsg::Failed(error),
            };
            let _ = tx.send(message);
            continue;
        }
        match cmd {
            UiCmd::Navigate(..) | UiCmd::SessionOwned(..) => unreachable!("command scope must be unwrapped before dispatch"),
            UiCmd::ClearSession => {
                let mut clear = || {
                    current = None;
                    ws_generation.fetch_add(1, Ordering::SeqCst);
                };
                if let Some(navigation) = &navigation { navigation.commit(clear); } else { clear(); }
            }
            UiCmd::OpenSession(id) => {
                task_watches.retain(|(sid, _, _), flag| {
                    if sid == &id {
                        true
                    } else {
                        flag.store(true, Ordering::SeqCst);
                        false
                    }
                });
                let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "已打开会话 {id}", &[("id", (id).to_string())])));
                match fetch_reconcile_message(&http, &id, "main") {
                    Ok(page) => {
                        let _ = tx.send(page);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(e));
                    }
                }
                fetch_queued(&http, &id, &tx);
                let agent_ids = discovered_agent_ids(&http, &id);
                let _ = tx.send(BackendMsg::Agents(agent_ids.clone()));
                let apply = || {
                    current = Some(id.clone());
                    spawn_ws_for_agent(&http, &ws_generation, &id, agent_ids, false, &tx);
                };
                if let Some(navigation) = &navigation { navigation.commit(apply); } else { apply(); }
            }
            UiCmd::OpenAgentView(id, agent_id) => {
                match fetch_reconcile_message(&http, &id, &agent_id) {
                    Ok(message) => {
                        let _ = tx.send(message);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "加载 agent 记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::NewSessionIn(root, swarm, tower, worktree_req) => {
                match create_session(&http, &root, swarm, worktree_req.as_ref()) {
                    Ok(id) => {
                        if tower {
                            let _ = http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/profile"),
                                Some(json!({ "agent_config": { "tower_mode": true } })),
                            );
                        }
                        navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &id);
                        let tx = SessionBackendSender::session(&tx.raw(), &id, "main");
                        let _ = tx.send(BackendMsg::Turns(vec![]));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::NewSession(swarm, tower, worktree_req) => {
                match create_session(&http, "", swarm, worktree_req.as_ref()) {
                    Ok(id) => {
                        if tower {
                            let _ = http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/profile"),
                                Some(json!({ "agent_config": { "tower_mode": true } })),
                            );
                        }
                        navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &id);
                        let tx = SessionBackendSender::session(&tx.raw(), &id, "main");
                        let _ = tx.send(BackendMsg::Turns(vec![]));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchGitBranches(root) => {
                let value = match resolve_workspace_id(&http, &root) {
                    Some(id) => req_or_error(
                        &http,
                        "GET",
                        &format!(
                            "/api/v1/workspaces/{}/git/branches",
                            url_escape_segment(&id)
                        ),
                    ),
                    None => json!({ "error": "workspace not found" }),
                };
                let _ = tx.send(BackendMsg::GitBranches(root, value));
            }
            UiCmd::SessionWorktreeAction(id, segment, body) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/worktree:{segment}"),
                    Some(body),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                        let _ = tx.send(BackendMsg::WorktreeActionDone);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::WorktreeActionDone);
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "工作树操作失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::PluginUpdatesCheck => {
                let value = req_or_error(&http, "GET", "/api/v1/plugins/updates");
                let _ = tx.send(BackendMsg::PluginUpdates(value));
            }
            UiCmd::PluginInfoFetch(id) => {
                let value = req_or_error(
                    &http,
                    "GET",
                    &format!("/api/v1/plugins/{}", url_escape_segment(&id)),
                );
                let _ = tx.send(BackendMsg::PluginInfo(value));
            }
            UiCmd::PluginMarketFetch(source) => {
                let url = match &source {
                    Some(s) if !s.is_empty() => {
                        format!("/api/v1/plugins/marketplace?source={}", url_escape_segment(s))
                    }
                    _ => "/api/v1/plugins/marketplace".to_string(),
                };
                let value = req_or_error(&http, "GET", &url);
                let _ = tx.send(BackendMsg::PluginMarketplace(value));
            }
            UiCmd::WorktreeBatchRemove(paths, delete_branch) => {
                let total = paths.len();
                let mut failures: Vec<(String, String)> = Vec::new();
                for path in &paths {
                    let mut body = json!({ "path": path });
                    if delete_branch {
                        body["delete_branch"] = Value::Bool(true);
                    }
                    if total > 1 {
                        body["batch_count"] = json!(total);
                    }
                    if let Err(e) = http.request("POST", "/api/v1/worktrees:remove", Some(body)) {
                        failures.push((path.clone(), e));
                    }
                }
                let list = req_or_error(&http, "GET", "/api/v1/worktrees");
                let _ = tx.send(BackendMsg::WorktreeBatchResult(failures, list));
            }
            UiCmd::OpenBrowserUrl(url) => {
                let _ = tx.send(BackendMsg::OpenBrowserUrl(url));
            }
            UiCmd::PickFiles(origin) => {
                #[cfg(windows)]
                {
                    let pick_title = t(initial_locale(), "dialog.pickFiles.title").replace('\'', "''");
                    let script = format!("Add-Type -AssemblyName System.Windows.Forms\n$d = New-Object System.Windows.Forms.OpenFileDialog\n$d.Multiselect = $true\n$d.Title = '{pick_title}'\nif ($d.ShowDialog() -eq 'OK') {{ $d.FileNames | ForEach-Object {{ Write-Output $_ }} }}");
                    let mut cmd = Command::new("powershell");
                    cmd.args(["-NoProfile", "-STA", "-Command", &script]);
                    #[cfg(windows)]
                    {
                        use std::os::windows::process::CommandExt;
                        cmd.creation_flags(0x0800_0000);
                    }
                    match run_owned_picker(cmd, &control) {
                        Ok(out) => {
                            let text = String::from_utf8_lossy(&out.stdout);
                            let paths: Vec<String> = text
                                .lines()
                                .map(|l| l.trim().to_string())
                                .filter(|l| !l.is_empty())
                                .collect();
                            if !paths.is_empty() {
                                let _ = tx.send(BackendMsg::FilesPickedCount(origin.clone(), paths.len()));
                                for path in paths {
                                    if std::path::Path::new(&path).is_dir() {
                                        let _ = tx.send(BackendMsg::FolderDropped(origin.clone(), path));
                                    } else {
                                        match upload_file(&http, &path, &origin) {
                                            Ok(file) => {
                                                let _ = tx.send(BackendMsg::Uploaded(file.origin.clone(), file));
                                            }
                                            Err(e) => {
                                                let _ = tx.send(BackendMsg::UploadFailed(origin.clone(), e));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "打开文件选择器失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = tx.send(BackendMsg::Status(tr_text(initial_locale(), "文件选择器仅支持 Windows")));
                }
            }
            UiCmd::FetchUserInfo => {
                let (info, revoked, status, error_code) =
                    match http.request_detailed_retry("GET", "/api/v1/oauth/userinfo", None) {
                        Ok(data) => {
                            let code = data
                                .get("errorCode")
                                .or_else(|| data.get("error_code"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let revoked = managed_ws_is_revoked(&code)
                                || data
                                    .get("message")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .contains("REASON_BUSINESS_MEMBER");
                            let status = data.get("status").and_then(Value::as_i64);
                            if matches!(data["kind"].as_str(), Some("ok") | Some("error")) {
                                crate::apps::desktop::src::renderer::lib::feedbackReceipt::observe_native_feedback_account(&http, None, data["userInfo"]["userId"].as_str());
                            }
                            let info = if data.get("kind").and_then(Value::as_str)
                                == Some("error")
                            {
                                None
                            } else {
                                Some(data)
                            };
                            (info, revoked, status, code)
                        }
                        Err((code, msg, _details)) => {
                            let revoked = managed_ws_is_revoked(&msg)
                                || msg.contains("REASON_BUSINESS_MEMBER_REMOVED")
                                || msg.contains("REASON_BUSINESS_MEMBER_DISABLED");
                            let status = if code > 0 && code < 600 {
                                Some(code)
                            } else {
                                None
                            };
                            (None, revoked, status, String::new())
                        }
                    };
                let _ = tx.send(BackendMsg::UserInfoReady(
                    info,
                    revoked,
                    status,
                    error_code,
                ));
            }
            UiCmd::FetchManagedWorkspaces => {
                let (rows, error, revoked) =
                    match http.request_detailed_retry("GET", "/api/v1/oauth/workspaces", None) {
                        Ok(data) => {
                            let code = data
                                .get("error_code")
                                .or_else(|| data.get("errorCode"))
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let revoked = managed_ws_is_revoked(code);
                            let (rows, error) = parse_managed_workspaces(&data);
                            (rows, error, revoked)
                        }
                        Err((_code, msg, _details)) => {
                            let revoked = managed_ws_is_revoked(&msg)
                                || msg.contains("REASON_BUSINESS_MEMBER");
                            (Vec::new(), Some(msg), revoked)
                        }
                    };
                let _ = tx.send(BackendMsg::ManagedWorkspacesReady(rows, error, revoked));
            }
            UiCmd::SwitchManagedWorkspace(target) => {
                let switching_key = managed_ws_target_key(&target);
                let body = json!({ "target": target });
                match http.request_detailed_retry(
                    "POST",
                    "/api/v1/oauth/workspaces/switch",
                    Some(body),
                ) {
                    Ok(data) => {
                        if data.get("kind").and_then(Value::as_str) == Some("error") {
                            let code = data
                                .get("error_code")
                                .or_else(|| data.get("errorCode"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let msg = data
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let st = data.get("status").and_then(Value::as_i64);
                            let _ = tx.send(BackendMsg::ManagedWorkspaceSwitchFailed(
                                Some(code),
                                Some(msg),
                                st,
                            ));
                        } else {
                            let warning = data
                                .get("warning")
                                .and_then(Value::as_str)
                                .map(|s| s.to_string());
                            let echoed = data
                                .get("target")
                                .cloned()
                                .unwrap_or_else(|| json!({ "kind": "personal" }));
                            let _ = tx.send(BackendMsg::ManagedWorkspaceSwitched(
                                switching_key,
                                warning,
                                echoed,
                            ));
                            send_sessions(&http, &tx);
                        }
                    }
                    Err((code, msg, _details)) => {
                        let st = if code > 0 && code < 600 { Some(code) } else { None };
                        let _ = tx.send(BackendMsg::ManagedWorkspaceSwitchFailed(
                            None,
                            Some(msg),
                            st,
                        ));
                    }
                }
            }
            UiCmd::GoalControl(id, action, objective) => {
                let mut agent_config = json!({ "goal_control": action });
                if let Some(obj) = objective {
                    agent_config["goal_objective"] = Value::String(obj);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已更新目标".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(e));
                    }
                }
            }
            UiCmd::PluginMcpToggle(id, server_name, enabled) => {
                let verb = if enabled { "enable" } else { "disable" };
                match http.request(
                    "POST",
                    &format!(
                        "/api/v1/plugins/{}/mcp-servers/{}:{verb}",
                        url_escape_segment(&id),
                        url_escape_segment(&server_name)
                    ),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let info = req_or_error(
                            &http,
                            "GET",
                            &format!("/api/v1/plugins/{}", url_escape_segment(&id)),
                        );
                        let _ = tx.send(BackendMsg::PluginInfo(info));
                        let _ = tx.send(BackendMsg::Status("已更新插件 MCP 服务器状态".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::PluginInfo(json!({ "error": e })));
                    }
                }
            }
            UiCmd::ClientConfigFetch(name) => {
                let config = match http.request(
                    "GET",
                    &format!("/api/v1/client-configs/{}", url_escape_segment(&name)),
                    None,
                ) {
                    Ok(data) => data.get("config").cloned().unwrap_or(Value::Null),
                    Err(_) => Value::Null,
                };
                let _ = tx.send(BackendMsg::ClientConfig(name, config));
            }
            UiCmd::ResourceConfigFetch(name, client_version) => {
                let path = format!(
                    "/api/v1/resource-configs/{}?client_version={}",
                    url_escape_segment(&name),
                    url_escape_segment(&client_version)
                );
                let item = match http.request("GET", &path, None) {
                    Ok(data) => data
                        .get("item")
                        .filter(|item| !item.is_null())
                        .cloned(),
                    Err(_) => None,
                };
                let _ = tx.send(BackendMsg::ResourceConfigItem(name, item));
            }
            UiCmd::ResourceConfigShown(name, id) => {
                let path = format!(
                    "/api/v1/resource-configs/{}/shown",
                    url_escape_segment(&name)
                );
                let ok = http
                    .request("POST", &path, Some(json!({ "id": id })))
                    .is_ok();
                let _ = tx.send(BackendMsg::ResourceConfigShown(name, id, ok));
            }
            UiCmd::UiPrefRefresh {
                legacy,
                imported,
                client_id,
            } => {
                let outcome = ui_pref_fetch_snapshot(&http, &legacy, imported, &client_id);
                let _ = tx.send(BackendMsg::UiPrefLoaded(outcome));
            }
            UiCmd::UiPrefFlush { ops, client_id } => {
                let result = http.request_detailed(
                    "PATCH",
                    "/api/v1/ui-preferences",
                    Some(json!({ "ops": ops, "client_id": client_id })),
                );
                let _ = tx.send(BackendMsg::UiPrefPatchDone(ops, result));
            }
            UiCmd::ConfigModelsFetch => {
                let value = req_or_error(&http, "GET", "/api/v1/config");
                let _ = tx.send(BackendMsg::ConfigModels(value));
            }
            UiCmd::WorktreeLookup(path) => {
                let value = match http.request(
                    "POST",
                    "/api/v1/worktrees:lookup",
                    Some(json!({ "path": path })),
                ) {
                    Ok(data) => data,
                    Err(e) => json!({ "error": e }),
                };
                let _ = tx.send(BackendMsg::WorktreeLookup(path, value));
            }
            UiCmd::NewSessionWithText(text, attachments, skills, swarm, tower, worktree_req) => match create_session_for_attachments(&http, &attachments, swarm, worktree_req.as_ref()) {
                Ok(id) => {
                    if tower {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "tower_mode": true } })),
                        );
                    }
                    navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &id);
                    send_sessions(&http, &tx);
                    submit_prompt(&http, &id, &text, &attachments, &skills, swarm, tower, &tx, 1, None);
                    let _ = http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/title/generate"),
                        Some(json!({})),
                    );
                    send_sessions(&http, &tx);
                }
                Err(e) => {
                    let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                }
            },
            UiCmd::NewSessionWithSkill(name, path, args, swarm, tower, worktree_req) => match create_session(&http, "", swarm, worktree_req.as_ref()) {
                Ok(id) => {
                    if tower {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "tower_mode": true } })),
                        );
                    }
                    navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &id);
                    let tx = SessionBackendSender::session(&tx.raw(), &id, "main");
                    send_sessions(&http, &tx);
                    let mut body = json!({ "prompt_id": promptId::newPromptId() });
                    if !path.is_empty() {
                        body["path"] = Value::String(path);
                    }
                    if let Some(a) = args {
                        let a = resolve_session_references_http(&http, &a);
                        if !a.is_empty() {
                            body["args"] = Value::String(a);
                        }
                    }
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                        Some(body),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                            if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                                let _ = tx.send(page);
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                    send_sessions(&http, &tx);
                }
                Err(e) => {
                    let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                }
            },
            UiCmd::SendPrompt(id, text, attachments, skills, swarm, tower) => {
                submit_prompt(&http, &id, &text, &attachments, &skills, swarm, tower, &tx, 1, None);
            }
            UiCmd::FlushLocalQueued(entry_id, id, text, attachments, skills, swarm, tower) => {
                submit_prompt_for_queue_flush(
                    &http, &id, &text, &attachments, &skills, swarm, tower, &tx, &entry_id,
                );
            }
            UiCmd::QueueAction(request) => {
                let http_action = http.clone();
                let tx_action = tx.clone();
                std::thread::spawn(move || {
                    let reply = execute_queue_action(&http_action, &request);
                    let _ = tx_action.send(BackendMsg::QueueActionSettled(reply));
                });
            }
            UiCmd::SteerQueued(id, prompt_ids) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/prompts:steer"),
                    Some(json!({ "prompt_ids": prompt_ids.clone() })),
                ) {
                    Ok(data) => {
                        let listed = data
                            .get("prompt_ids")
                            .and_then(Value::as_array)
                            .map(|ids| {
                                prompt_ids.iter().all(|pid| {
                                    ids.iter().any(|v| v.as_str() == Some(pid.as_str()))
                                })
                            })
                            .unwrap_or(true);
                        let steered = data.get("steered").and_then(Value::as_bool).unwrap_or(false)
                            && listed;
                        let _ = tx.send(BackendMsg::Status(
                            if steered { "已转向当前回合" } else { "转向被拒绝" }.into(),
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", (e).to_string())])));
                    }
                }
                fetch_queued(&http, &id, &tx);
            }
            UiCmd::AbortQueued(id, prompt_id) => {
                match abort_queued_prompt(&http, &id, "main", &prompt_id) {
                    Ok(aborted) => {
                        let _ = tx.send(BackendMsg::Status(
                            if aborted {
                                "已取消排队任务".into()
                            } else {
                                "取消失败：任务可能已开始执行".into()
                            },
                        ));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "取消失败: {e}", &[("e", (e).to_string())])));
                    }
                }
                fetch_queued(&http, &id, &tx);
            }
            UiCmd::SteerNow(id, text, attachments, skills, swarm, tower) => {
                let prompt_id = promptId::newPromptId();
                let resolved_text = resolve_session_references_http(&http, &text);
                let mut body = json!({
                    "prompt_id": prompt_id.clone(),
                    "content": prompt_content_parts(&resolved_text, &attachments),
                });
                if !skills.is_empty() {
                    body["skills"] = skills_json(&skills);
                }
                if swarm {
                    body["swarm_mode"] = Value::Bool(true);
                }
                if tower {
                    body["tower_mode"] = Value::Bool(true);
                }
                let path = format!("/api/v1/sessions/{id}/steer");
                match crate::packages::app_client::src::client::submit_retry::submit_with_network_retry(|| http.request("POST", &path, Some(body.clone())).map_err(|message| crate::packages::app_client::src::client::submit_retry::SubmitError { is_network: true, message }), |_| {}) {
                    Ok(data) => {
                        if prompt_submit_failed(&data) {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "发送失败: prompt {pid} failed before its turn started", &[("pid", prompt_id.clone())])));
                        } else if data.get("status").and_then(Value::as_str) == Some("queued") {
                            match http.request(
                                "POST",
                                &format!("/api/v1/sessions/{id}/prompts:steer"),
                                Some(json!({ "prompt_ids": [prompt_id.clone()] })),
                            ) {
                                Ok(steer) => {
                                    let listed = steer
                                        .get("prompt_ids")
                                        .and_then(Value::as_array)
                                        .map(|ids| {
                                            ids.iter()
                                                .any(|v| v.as_str() == Some(prompt_id.as_str()))
                                        })
                                        .unwrap_or(true);
                                    let steered = steer
                                        .get("steered")
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false)
                                        && listed;
                                    let _ = tx.send(BackendMsg::Status(
                                        if steered {
                                            "已转向当前回合".into()
                                        } else {
                                            "已排队".into()
                                        },
                                    ));
                                }
                                Err(e) => {
                                    if e.contains("api code 40402") {
                                        let _ = tx.send(BackendMsg::Status("已排队".into()));
                                    } else {
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", e.clone())])));
                                    }
                                }
                            }
                            fetch_queued(&http, &id, &tx);
                        } else {
                            let _ = tx.send(BackendMsg::Status("已转向当前回合".into()));
                            fetch_queued(&http, &id, &tx);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "转向失败: {e}", &[("e", e.message)])));
                    }
                }
            }
            UiCmd::AbortPrompt(id, prompt_id) => {
                if prompt_id.is_empty() {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}:cancel"),
                        Some(json!({})),
                    ) {
                        Ok(data) => {
                            if data.get("cancelled").and_then(Value::as_bool).unwrap_or(false) {
                                let _ = tx.send(BackendMsg::Status("正在停止…".into()));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                } else {
                    match http.request_allow(
                        "POST",
                        &format!("/api/v1/sessions/{id}/prompts/{prompt_id}:abort"),
                        None,
                        40903,
                    ) {
                        Ok(data) => {
                            if data.get("aborted").and_then(Value::as_bool).unwrap_or(false) {
                                let _ = tx.send(BackendMsg::Status("已中止当前提示词".into()));
                            }
                            fetch_queued(&http, &id, &tx);
                        }
                        Err(e) => {
                            if !e.contains("api code 40402") {
                                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                            }
                            fetch_queued(&http, &id, &tx);
                        }
                    }
                }
            }
            UiCmd::UndoTurn(id, turn_id, opener_text, attachments) => {
                let retry_turn_id = turn_id.clone();
                let retry_opener = opener_text.clone();
                let retry_attachments = attachments.clone();
                match http.request_detailed_retry(
                    "POST",
                    &format!("/api/v1/sessions/{id}:undo"),
                    Some(json!({ "turn_id": turn_id, "agent_id": "main" })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Undone(opener_text, attachments));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Undo {
                                    id,
                                    turn_id: retry_turn_id,
                                    opener_text: retry_opener,
                                    attachments: retry_attachments,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "撤销失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::UploadFile(path, origin) => {
                if std::path::Path::new(&path).is_dir() {
                    let _ = tx.send(BackendMsg::FolderDropped(origin.clone(), path));
                } else {
                    match upload_file(&http, &path, &origin) {
                        Ok(file) => {
                            let _ = tx.send(BackendMsg::Uploaded(file.origin.clone(), file));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::UploadFailed(origin.clone(), e));
                        }
                    }
                }
            }
            UiCmd::SideChatOpen(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:btw"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let agent_id = data
                            .get("agent_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        if agent_id.is_empty() {
                            let _ = tx.send(BackendMsg::SideFailed(
                                "打开侧边聊天失败: 未返回 agent_id".into(),
                            ));
                        } else {
                            let agent_gen = side_generations
                                .entry(agent_id.clone())
                                .or_insert_with(|| Arc::new(AtomicU64::new(0)))
                                .clone();
                            spawn_ws_for_agent(
                                &http,
                                &agent_gen,
                                &id,
                                vec![agent_id.clone()],
                                true,
                                &tx,
                            );
                            let _ = tx.send(BackendMsg::SideOpened(agent_id.clone()));
                            let tx = SessionBackendSender::new(tx.raw(), Some(session_snapshot_owner(&id, &agent_id, "turns", true)));
                            match fetch_turns_page_for(&http, &id, &agent_id) {
                                Ok(page) => { let _ = tx.send(BackendMsg::SidePage(page)); }
                                Err(error) => { let _ = tx.send(BackendMsg::SideStatus(error)); }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SideFailed(format!(
                            "打开侧边聊天失败: {e}"
                        )));
                    }
                }
            }
            UiCmd::SideChatSend(id, agent_id, text, attachments, skills, model, thinking, perm, plan, swarm) => {
                submit_side_prompt(
                    &http, &id, &agent_id, &text, &attachments, &skills, &model, &thinking, &perm,
                    plan, swarm, &tx,
                );
            }
            UiCmd::SideChatCancel(id, agent_id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:cancel"),
                    Some(json!({ "agent_id": agent_id })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::SideStatus("已中断侧边生成".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SideStatus(tr_fmt_named(initial_locale(), "中断失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SideChatRefresh(id, agent_id) => {
                match fetch_turns_page_for(&http, &id, &agent_id) {
                    Ok(page) => { let _ = tx.send(BackendMsg::SidePage(page)); }
                    Err(error) => { let _ = tx.send(BackendMsg::SideStatus(error)); }
                }
            }
            UiCmd::MentionSuggest(root, query, gen) => {
                let results = match http.request(
                    "POST",
                    "/api/v1/fs:suggest",
                    Some(json!({ "roots": [root.clone()], "query": query, "limit": 20 })),
                ) {
                    Ok(data) => data
                        .get("items")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|h| h.get("path").and_then(Value::as_str).map(|s| s.to_string()))
                                .collect()
                        })
                        .unwrap_or_default(),
                    Err(_) => local_file_suggest(&root, &query),
                };
                let _ = tx.send(BackendMsg::MentionResults(gen, results));
            }
            UiCmd::SideChatClose(id, agent_id) => {
                match http.request_allow(
                    "POST",
                    &format!("/api/v1/sessions/{id}/agents/{agent_id}:close"),
                    Some(json!({})),
                    40401,
                ) {
                    Ok(_) => {
                        if let Some(gen) = side_generations.get(&agent_id) {
                            gen.fetch_add(1, Ordering::SeqCst);
                        }
                        let _ = tx.send(BackendMsg::SideClosed(agent_id.clone()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "关闭侧边 agent 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchWarnings(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/warnings"), None) {
                    Ok(data) => {
                        let warnings = data
                            .get("warnings")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|w| match w {
                                        Value::String(s) => s.clone(),
                                        other => {
                                            let msg = other
                                                .get("message")
                                                .or_else(|| other.get("title"))
                                                .or_else(|| other.get("kind"))
                                                .and_then(Value::as_str)
                                                .unwrap_or("");
                                            msg.to_string()
                                        }
                                    })
                                    .filter(|s| !s.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::Warnings(warnings));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "警告加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshOperations(id) => {
                match fetch_operation_rows(&http, &id) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::Operations(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "操作记录加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::OperationUndo(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:undo"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::OperationRedo(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:redo"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::PredictNext(id, expected_turn_id) => {
                let prediction_id = promptId::newPromptId();
                let prediction = match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:predict-prompt"),
                    Some(json!({
                        "prediction_id": prediction_id,
                        "expected_turn_id": expected_turn_id,
                    })),
                ) {
                    Ok(data) => data
                        .get("prediction")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string()),
                    Err(_) => None,
                };
                let _ = tx.send(BackendMsg::PredictionReady(
                    prediction,
                    prediction_id,
                    id.clone(),
                ));
            }
            UiCmd::TakeoverSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:takeover"),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已接管会话锁".into()));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                        fetch_queued(&http, &id, &tx);
                        spawn_ws_for(&http, &ws_generation, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::OccupiedConfirm(retry, takeover) => {
                let session_id = match &retry {
                    OccupiedRetry::Prompt { id, .. } => id.clone(),
                    OccupiedRetry::Compact { id, .. } => id.clone(),
                    OccupiedRetry::Undo { id, .. } => id.clone(),
                    OccupiedRetry::ActivateSkill { id, .. } => id.clone(),
                };
                let mut takeover_failed = false;
                if takeover {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{session_id}:takeover"),
                        Some(json!({})),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已接管会话锁".into()));
                        }
                        Err(e) => {
                            takeover_failed = true;
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
                if !takeover_failed {
                    match retry {
                        OccupiedRetry::Prompt {
                            id,
                            prompt_id,
                            text,
                            attachments,
                            skills,
                            swarm,
                            tower,
                        } => {
                            submit_prompt(
                                &http,
                                &id,
                                &text,
                                &attachments,
                                &skills,
                                swarm,
                                tower,
                                &tx,
                                2,
                                Some(prompt_id),
                            );
                        }
                        OccupiedRetry::Compact { id, instruction } => {
                            let retry_instruction = instruction.clone();
                            let body = if instruction.trim().is_empty() {
                                json!({})
                            } else {
                                json!({ "instruction": instruction })
                            };
                            let path = format!("/api/v1/sessions/{id}:compact");
                            match http.request_detailed_retry("POST", &path, Some(body)) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                                    if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                                        let _ = tx.send(page);
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::Compact {
                                                id,
                                                instruction: retry_instruction,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "压缩失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                        OccupiedRetry::Undo {
                            id,
                            turn_id,
                            opener_text,
                            attachments,
                        } => {
                            let retry_turn_id = turn_id.clone();
                            let retry_opener = opener_text.clone();
                            let retry_attachments = attachments.clone();
                            match http.request_detailed_retry(
                                "POST",
                                &format!("/api/v1/sessions/{id}:undo"),
                                Some(json!({ "turn_id": turn_id, "agent_id": "main" })),
                            ) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Undone(opener_text, attachments));
                                    if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                                        let _ = tx.send(page);
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::Undo {
                                                id,
                                                turn_id: retry_turn_id,
                                                opener_text: retry_opener,
                                                attachments: retry_attachments,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "撤销失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                        OccupiedRetry::ActivateSkill {
                            id,
                            name,
                            path,
                            args,
                        } => {
                            let retry_path = path.clone();
                            let retry_args = args.clone();
                            let mut body = json!({ "prompt_id": promptId::newPromptId() });
                            if !path.is_empty() {
                                body["path"] = Value::String(path);
                            }
                            if let Some(args) = args {
                                let args = resolve_session_references_http(&http, &args);
                                if !args.is_empty() {
                                    body["args"] = Value::String(args);
                                }
                            }
                            match http.request_detailed_retry(
                                "POST",
                                &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                                Some(body),
                            ) {
                                Ok(_) => {
                                    let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                                    if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                                        let _ = tx.send(page);
                                    }
                                }
                                Err((code, msg, details)) => {
                                    if code == SESSION_OCCUPIED_CODE {
                                        let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                            session_id: id.clone(),
                                            holder_display: occupied_holder_display(&details),
                                            stage: 2,
                                            retry: OccupiedRetry::ActivateSkill {
                                                id,
                                                name,
                                                path: retry_path,
                                                args: retry_args,
                                            },
                                        }));
                                    } else {
                                        let e = detailed_error_string(code, &msg);
                                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            UiCmd::SetGoal(id, objective) => {
                match http.request(
                    "PATCH",
                    &format!("/api/v1/sessions/{id}/goal"),
                    Some(json!({ "objective": objective })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目标已设定".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(format!("设定目标失败: {e}")));
                    }
                }
            }
            UiCmd::SetPlanMode(id, enabled) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "plan_mode": enabled } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(
                            if enabled { "已进入计划模式" } else { "已退出计划模式" }.into(),
                        ));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "计划模式切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ExportZip(id) => {
                let body = json!({ "web_log": "", "web_log_bytes": 0, "web_log_entries": 0, "desktop": true });
                let export_result = http.request_bytes_post_timeout(&format!("/api/v1/sessions/{id}/export"), Some(&body), 300);
                let export_result = match export_result {
                    Err(e) if e.contains("api code 40001") => http.request_bytes_post_timeout(
                        &format!("/api/v1/sessions/{id}/export"),
                        Some(&json!({ "web_log": "" })),
                        300,
                    ),
                    other => other,
                };
                match export_result {
                    Ok(bytes) => {
                        let dir = Path::new(&workspace_root()).join("exports");
                        let dest = dir.join(format!("kimi-session-{id}.zip"));
                        match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&dest, &bytes)) {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.export.done").to_string()));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导出写入失败: {e}", &[("e", (e).to_string())])));
                            }
                        }
                    }
                    Err(e) => {
                        if e.contains("41301") {
                            let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.export.tooLarge").replace("{sessionId}", &id)));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导出失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::ExportSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/export-md"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let markdown = data
                            .get("markdown")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let filename = data
                            .get("filename")
                            .and_then(Value::as_str)
                            .unwrap_or("session.md")
                            .to_string();
                        let safe_name: String = filename
                            .chars()
                            .map(|c| if c == '/' || c == '\\' { '_' } else { c })
                            .collect();
                        let dir = Path::new(&workspace_root()).join("exports");
                        match std::fs::create_dir_all(&dir)
                            .and_then(|_| std::fs::write(dir.join(&safe_name), markdown))
                        {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.done").replace("{filename}", &filename)));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.failed").replace("{message}", &e.to_string())));
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.exportMd.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::CronRefresh(id) => {
                match fetch_cron_rows(&http, &id) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::CronTasks(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "定时任务加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CronAdd(id, cron, prompt) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/cron"),
                    Some(json!({ "cron": cron, "prompt": prompt, "recurring": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("定时任务已添加".into()));
                        if let Ok(rows) = fetch_cron_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::CronTasks(rows));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加定时任务失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CronRemove(id, task_id) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/cron/{task_id}"),
                    None,
                ) {
                    Ok(_) => {
                        if let Ok(rows) = fetch_cron_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::CronTasks(rows));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "删除定时任务失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetThinking(id, level) => {
                let thinking = Value::String(level);
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "thinking": thinking } })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "思考等级切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchSpec(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/spec"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::SpecData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "spec 加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SpecResume(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}/spec::resume"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("Spec 运行已恢复".into()));
                        if let Ok(data) = http.request("GET", &format!("/api/v1/sessions/{id}/spec"), None) {
                            let _ = tx.send(BackendMsg::SpecData(data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "恢复 Spec 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchEnvironment(id) => {
                let current = req_or_error(&http, "GET", &format!("/api/v1/sessions/{id}/runtime"));
                let _ = tx.send(BackendMsg::EnvData(current));
            }
            UiCmd::FetchChildren(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/children"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| ChildRow {
                                        id: c.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                                        title: c
                                            .get("title")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                    .filter(|c| !c.id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::Children(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "子会话加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ImportCandidatesFetch => {
                match http.request("GET", "/api/v1/sessions:import-candidates", None) {
                    Ok(data) => {
                        let rows = data
                            .get("candidates")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| ImportCand {
                                        session_id: c
                                            .get("session_id")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        source: c
                                            .get("source")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        path: c.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                        cwd: c.get("cwd").and_then(Value::as_str).unwrap_or("").to_string(),
                                    })
                                    .filter(|c| !c.session_id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::ImportCandidates(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "导入候选加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ImportSessions(ids) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions:import",
                    Some(json!({ "session_ids": ids })),
                ) {
                    Ok(data) => {
                        let imported = data
                            .get("imported")
                            .and_then(Value::as_array)
                            .map(|a| a.len())
                            .unwrap_or(0);
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "已导入 {imported} 个会话", &[("imported", (imported).to_string())])));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "导入失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreesFetch(workspace_id) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                    None,
                ) {
                    Ok(data) => {
                        let (rows, meta) = Desktop::parse_worktree_listing(&data);
                        let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "工作树加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeCreate(workspace_id, name, base, branch) => {
                let mut body = json!({});
                if !name.trim().is_empty() {
                    body["name"] = Value::String(name.trim().to_string());
                }
                if !base.trim().is_empty() {
                    body["base"] = Value::String(base.trim().to_string());
                }
                if !branch.trim().is_empty() {
                    body["branch"] = Value::String(branch.trim().to_string());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                    Some(body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("工作树已创建".into()));
                        if let Ok(data) = http.request(
                            "GET",
                            &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                            None,
                        ) {
                            let (rows, meta) = Desktop::parse_worktree_listing(&data);
                            let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "创建工作树失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeInspectRemoval(workspace_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees:inspect-removal"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(check) => {
                        let _ = tx.send(BackendMsg::WorktreeRemovalCheck(check));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "工作树检查失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeOpenSession(path) => {
                match http.request(
                    "POST",
                    "/api/v1/sessions",
                    Some(json!({ "metadata": { "cwd": path } })),
                ) {
                    Ok(data) => match data.get("id").and_then(Value::as_str) {
                        Some(id) => {
                            let id = id.to_string();
                            navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &id);
                            let _ = SessionBackendSender::session(&tx.raw(), &id, "main").send(BackendMsg::Turns(vec![]));
                            send_sessions(&http, &tx);
                        }
                        None => {
                            let _ = tx.send(BackendMsg::Failed("建会话失败: 响应无 id".into()));
                        }
                    },
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "建会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeMoveSession(session_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{session_id}:move"),
                    Some(json!({ "work_dir": path })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::WorktreeMoved(session_id));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::WorktreeRemove(workspace_id, path, discard_all, force) => {
                let discard = if discard_all {
                    Value::String("all".to_string())
                } else {
                    let inspected = http.request(
                        "POST",
                        &format!("/api/v1/workspaces/{workspace_id}/worktrees:inspect-removal"),
                        Some(json!({ "path": path })),
                    );
                    match &inspected {
                        Ok(check) => match (
                            check.get("uncommitted_files").and_then(Value::as_i64),
                            check.get("unique_commits").and_then(Value::as_i64),
                        ) {
                            (Some(uncommitted), Some(unique)) => json!({
                                "uncommitted_files": uncommitted,
                                "unique_commits": unique,
                            }),
                            _ => {
                                let _ = tx.send(BackendMsg::Failed(
                                    "工作树检查响应缺少计数，已中止移除（未删除任何内容）".into(),
                                ));
                                Value::Null
                            }
                        },
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Failed(format!(
                                "工作树检查失败，已中止移除（未删除任何内容）: {e}"
                            )));
                            Value::Null
                        }
                    }
                };
                let mut remove_body = json!({ "path": path, "discard": discard.clone() });
                if force {
                    remove_body["force"] = Value::Bool(true);
                }
                if !discard.is_null() { match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/worktrees:remove"),
                    Some(remove_body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("工作树已移除".into()));
                        if let Ok(data) = http.request(
                            "GET",
                            &format!("/api/v1/workspaces/{workspace_id}/worktrees"),
                            None,
                        ) {
                            let (rows, meta) = Desktop::parse_worktree_listing(&data);
                            let _ = tx.send(BackendMsg::Worktrees(workspace_id, rows, meta));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移除工作树失败: {e}", &[("e", (e).to_string())])));
                    }
                } }
            }
            UiCmd::TurnFileChanges(id, turn_number) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/file-history/changes?turn_number={turn_number}"),
                    None,
                ) {
                    Ok(data) => {
                        let recorded = data.get("recorded").and_then(Value::as_bool).unwrap_or(true);
                        let rows = if recorded {
                            data.get("changes")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .map(|c| TurnChangeRow {
                                            path: c.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                            status: c
                                                .get("status")
                                                .and_then(Value::as_str)
                                                .unwrap_or("")
                                                .to_string(),
                                            additions: c.get("additions").and_then(Value::as_i64).unwrap_or(0),
                                            deletions: c.get("deletions").and_then(Value::as_i64).unwrap_or(0),
                                            binary: c.get("binary").and_then(Value::as_bool).unwrap_or(false),
                                            oversize: c.get("oversize").and_then(Value::as_bool).unwrap_or(false),
                                        })
                                        .collect()
                                })
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        let _ = tx.send(BackendMsg::TurnFiles(turn_number, rows.clone()));
                        let _ = tx.send(BackendMsg::TurnChanges(rows, !recorded));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "回合文件变更加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::TurnFileContent(id, turn_number, path) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/file-history/content?turn_number={turn_number}&path={}",
                        url_escape_segment(&path)),
                    None,
                ) {
                    Ok(data) => {
                        let content = data
                            .get("content")
                            .and_then(|c| c.get("content"))
                            .and_then(Value::as_str)
                            .unwrap_or("[该回合无结束版本内容]")
                            .to_string();
                        let _ = tx.send(BackendMsg::ChangeDiff(path, content));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, tr_fmt_named(initial_locale(), "读取失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SubmitFeedback(request, content, include_session, category) => {
                let http = http.clone();
                let tx = tx.raw();
                let session = request.target.session_id().map(str::to_string);
                let locale = initial_locale();
                std::thread::spawn(move || {
                    use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{submit_native_feedback_with_identity, FeedbackAttachment};
                    let result = (|| {
                        request.cancel.cancellation().check()?;
                        if !matches!(request.target, NativeFeedbackTarget::Global { .. }) { return Err("Invalid global feedback target".to_string()); }
                        if include_session && session.as_deref().is_some_and(|session| http.host_router.ownerOf(session) != request.host_id) {
                            return Err("Feedback session owner changed".to_string());
                        }
                        let mut body = json!({
                            "kind": "global", "source": "user_menu", "category": category,
                            "content": content, "client": "desktop", "upload_logs": false,
                            "upload_session": include_session && session.is_some(),
                        });
                        let mut attachments = Vec::new();
                        if let Some(session) = session.as_ref().filter(|_| include_session) {
                            body["session_id"] = json!(session);
                            attachments.push(FeedbackAttachment::Session { session_id: session.clone() });
                        }
                        submit_native_feedback_with_identity(http.clone(), body, attachments, session, true, locale, request.cancel.clone()).map(|(id, _)| id)
                    })();
                    match result {
                        Ok(id) => { request.bind_receipt(&http, id); let _ = tx.send(BackendMsg::FeedbackCreated(request, id)); }
                        Err(error) => { let _ = tx.send(BackendMsg::FeedbackFailed(request, false, error)); }
                    }
                });
            }
            UiCmd::FetchComposerSkills(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/skills"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("skills")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter(|sk| {
                                        sk.get("scopes").and_then(Value::as_array).is_none_or(|scopes| {
                                            scopes.iter().any(|s| s.as_str() == Some("desktop"))
                                        })
                                    })
                                    .filter_map(|sk| {
                                        let name = sk.get("name")?.as_str()?.to_string();
                                        let path = sk
                                            .get("path")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        Some((name, path))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::ComposerSkills(rows));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::FetchMedia(file_id, origin) => {
                let encoded_id = origin.media_key(&file_id);
                let result = attachment_media_path(&http, &origin, &file_id).and_then(|path| http.request_bytes(&path));
                match result {
                    Ok(bytes) => {
                        use sha2::{Digest, Sha256};
                        let safe = format!("{:x}", Sha256::digest(encoded_id.as_bytes()));
                        let dir = kimi_home().join("media-cache");
                        let dest = dir.join(safe);
                        match std::fs::create_dir_all(&dir)
                            .and_then(|_| std::fs::write(&dest, &bytes))
                        {
                            Ok(_) => {
                                let _ = tx.send(BackendMsg::MediaReady(
                                    encoded_id,
                                    dest.to_string_lossy().to_string(),
                                ));
                            }
                            Err(e) => {
                                let _ = tx.send(BackendMsg::MediaFailed(format!(
                                    "{encoded_id}:{e}"
                                )));
                            }
                        }
                    }
                    Err(_) => {
                        let _ = tx.send(BackendMsg::MediaFailed(encoded_id));
                    }
                }
            }
            UiCmd::RateEvaluate(id, turn_id) => {
                let http_eval = http.clone();
                let tx_eval = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(2000));
                    let started = std::time::Instant::now();
                    let offer = match http_eval.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/rating"),
                        Some(json!({ "op": "evaluate", "turn_id": turn_id })),
                    ) {
                        Ok(data) if started.elapsed() <= Duration::from_millis(10_000) => data
                            .get("appearance")
                            .cloned()
                            .filter(|a| !a.is_null()),
                        _ => None,
                    };
                    let _ = tx_eval.send(BackendMsg::RatingOffer(id, offer));
                });
            }
            UiCmd::RateReport(id, body) => {
                let _ = http.request("POST", &format!("/api/v1/sessions/{id}/rating"), Some(body));
            }
            UiCmd::RateDelayRespond(_id, _appearance_id, _response, gen) => {
                let tx_resp = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(3000));
                    let _ = tx_resp.send(BackendMsg::RatingRespondDue(gen));
                });
            }
            UiCmd::RateDelayClose(gen) => {
                let tx_close = tx.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(1600));
                    let _ = tx_close.send(BackendMsg::RatingClosed(gen));
                });
            }
            UiCmd::FetchHelloWorld(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/hello-world"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "Hello World 状态加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::HelloWorldStage(id, stage) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/hello-world:stage"),
                    Some(json!({ "stage": stage })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "推进 Hello World 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::HelloWorldWaive(id, item) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/hello-world:waive"),
                    Some(json!({ "item": item })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::HelloWorldData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "跳过项失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchTower(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/tower"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::TowerData(data));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::ClearPlan(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:clear-plan"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.plan.cleared").to_string()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "清除计划失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::InitSession(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:init"), Some(json!({}))) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.init.done").to_string()));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.init.failed").replace("{message}", &e)));
                    }
                }
            }
            command @ (UiCmd::OptimizePrompt { .. } | UiCmd::CancelOptimizePrompt(..)) => {
                prompt_optimizer.handle_command(command, &http, &tx);
            }
            UiCmd::OptimizeGoal(id, objective, completion_criterion, answers, seq) => {
                match crate::packages::app_core::src::api::daemon::client::optimize_goal(
                    &http,
                    &id,
                    &objective,
                    completion_criterion.as_deref(),
                    answers.as_deref(),
                    None,
                    None,
                ) {
                    Ok(res) => {
                        let _ = tx.send(BackendMsg::GoalOptimizeResult(seq, id, res));
                    }
                    Err(e) => {
                        let code = e
                            .strip_prefix("api code ")
                            .and_then(|rest| rest.split(':').next())
                            .and_then(|num| num.trim().parse::<i64>().ok());
                        let _ = tx.send(BackendMsg::GoalOptimizeFailed(seq, code, e));
                    }
                }
            }
            UiCmd::EditSessionGoal(id, objective, completion_criterion) => {
                let res = crate::packages::app_core::src::api::daemon::client::edit_session_goal(
                    &http,
                    &id,
                    &objective,
                    completion_criterion.as_deref(),
                );
                match &res {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "status.goalEditSave").to_string()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(e.clone()));
                    }
                }
                let _ = tx.send(BackendMsg::GoalEdited(res));
            }
            UiCmd::ScreenshotAttach(origin) => {
                match capture_screenshot_full()
                    .and_then(|path| upload_file(&http, &path.to_string_lossy(), &origin))
                {
                    Ok(file) => {
                        let _ = tx.send(BackendMsg::Uploaded(file.origin.clone(), file));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::UploadFailed(origin.clone(), e));
                    }
                }
            }
            UiCmd::SuperEventsStart => {
                spawn_super_events(&http, &super_generation, &tx);
            }
            UiCmd::SetModes(id, swarm, tower) => {
                let mut agent_config = json!({});
                if let Some(swarm) = swarm {
                    agent_config["swarm_mode"] = Value::Bool(swarm);
                }
                if let Some(tower) = tower {
                    agent_config["tower_mode"] = Value::Bool(tower);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "模式切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ScreenshotAttachRegion(x, y, w, h, origin) => {
                match capture_screenshot_region(x, y, w, h)
                    .and_then(|path| upload_file(&http, &path.to_string_lossy(), &origin))
                {
                    Ok(file) => {
                        let _ = tx.send(BackendMsg::Uploaded(file.origin.clone(), file));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::UploadFailed(origin.clone(), e));
                    }
                }
            }
            UiCmd::ScreenshotCaptureFrame(x, y, w, h) => {
                match capture_screenshot_raw_region(x, y, w, h) {
                    Ok((fw, fh, rgba)) => {
                        let _ = tx.send(BackendMsg::ShotFrameCaptured(rgba, fw, fh));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ShotFrameFailed(e));
                    }
                }
            }
            UiCmd::OpenInApp(id, app_id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else if app_id.is_empty()
                    || path.trim().is_empty()
                    || path
                        .chars()
                        .any(|c| c == '"' || (c as u32) < 0x20 || (c as u32) == 0x7f)
                {
                    let _ = tx.send(BackendMsg::Status("打开方式参数无效".into()));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:open-in"),
                        Some(json!({ "app_id": app_id, "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已在应用中打开".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "打开失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::DeleteSession(id, remove_worktree, delete_branch) => {
                let mut body = json!({});
                if remove_worktree {
                    body["remove_worktree"] = Value::Bool(true);
                    body["delete_branch"] = Value::Bool(delete_branch);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:delete"),
                    Some(body),
                ) {
                    Ok(data) => {
                        if current.as_deref() == Some(id.as_str()) {
                            current = None;
                            ws_generation.fetch_add(1, Ordering::SeqCst);
                        }
                        let outcome = data
                            .get("worktree")
                            .and_then(|w| w.get("outcome"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if outcome == "failed" {
                            let _ = tx.send(BackendMsg::Status(
                                "会话已删除，但工作树目录保留（删除失败）".into(),
                            ));
                        } else {
                            let _ = tx.send(BackendMsg::Status("会话已删除".into()));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "删除会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::InspectWorktrees(paths) => {
                let value = match http.request(
                    "POST",
                    "/api/v1/worktrees:inspect",
                    Some(json!({ "paths": paths })),
                ) {
                    Ok(data) => data,
                    Err(e) => json!({ "error": e }),
                };
                let _ = tx.send(BackendMsg::WorktreeInspect(value));
            }
            UiCmd::MoveSession(id, work_dir) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:move"),
                    Some(json!({ "work_dir": work_dir })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("会话已移动".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动会话失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionAdminFetch(request, query) => {
                let http = http.clone();
                let tx = tx.raw();
                std::thread::spawn(move || {
                    let result = if request.scope == http.addr {
                        fetch_session_admin_page(&http, &query)
                    } else { Err("session admin backend changed before page fetch".into()) };
                    let _ = tx.send(BackendMsg::SessionAdminPage(request, result));
                });
            }
            UiCmd::SessionAdminSelectAll(request, query) => {
                let http = http.clone();
                let tx = tx.raw();
                std::thread::spawn(move || {
                    use crate::packages::app_client::src::client::useSessionAdmin::{collect_session_admin_ids, DesktopSessionAdminApi};
                    let result = if request.scope == http.addr {
                        collect_session_admin_ids(&DesktopSessionAdminApi { http }, &query)
                    } else { Err("session admin backend changed before selection fetch".into()) };
                    let _ = tx.send(BackendMsg::SessionAdminIds(request, result));
                });
            }
            UiCmd::SessionAdminRun(request, archived, ids) => {
                let http = http.clone();
                let tx = tx.raw();
                std::thread::spawn(move || {
                    let result = if request.scope != http.addr {
                        Err("session admin backend changed before batch action".into())
                    } else if ids.is_empty() {
                        Err("session admin batch requires at least one id".into())
                    } else if archived { archive_sessions(&http, &ids) } else { restore_sessions(&http, &ids) };
                    let refresh = result.as_ref().is_ok_and(|data| data.get("succeeded").and_then(Value::as_u64).unwrap_or(0) > 0);
                    let _ = tx.send(BackendMsg::SessionAdminAction(request, result));
                    if refresh { send_sessions(&http, &tx); }
                });
            }
            UiCmd::ArchiveSessions(ids) => {
                if ids.is_empty() {
                    let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({}), "归档")));
                    continue;
                }
                match archive_sessions(&http, &ids) {
                    Ok(data) => { let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "归档"))); }
                    Err(error) => { let _ = tx.send(BackendMsg::Failed(error)); }
                }
                send_sessions(&http, &tx);
                {
                    let http_fetch = http.clone();
                    let current_fetch = current.clone();
                    let tx_fetch = tx.clone();
                    std::thread::spawn(move || {
                        if let Ok(data) =
                            fetch_settings_section(&http_fetch, "sessionAdmin", &current_fetch)
                        {
                            let _ = tx_fetch
                                .send(BackendMsg::SettingsData("sessionAdmin".to_string(), data));
                        }
                    });
                }
            }
            UiCmd::RestoreSessions(ids) => {
                if ids.is_empty() {
                    let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({}), "恢复")));
                    continue;
                }
                match restore_sessions(&http, &ids) {
                    Ok(data) => { let _ = tx.send(BackendMsg::Status(batch_result_status(&data, "恢复"))); }
                    Err(error) => { let _ = tx.send(BackendMsg::Failed(error)); }
                }
                send_sessions(&http, &tx);
                {
                    let http_fetch = http.clone();
                    let current_fetch = current.clone();
                    let tx_fetch = tx.clone();
                    std::thread::spawn(move || {
                        if let Ok(data) =
                            fetch_settings_section(&http_fetch, "sessionAdmin", &current_fetch)
                        {
                            let _ = tx_fetch
                                .send(BackendMsg::SettingsData("sessionAdmin".to_string(), data));
                        }
                    });
                }
            }
            UiCmd::ReloadSession(id) => {
                match http.request("POST", &format!("/api/v1/sessions/{id}:reload"), Some(json!({}))) {
                    Ok(_) => {
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                        fetch_queued(&http, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "重新加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CancelPrediction(id, prediction_id, reason) => {
                let http_cancel = http.clone();
                std::thread::spawn(move || {
                    let _ = http_cancel.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}:cancel-prompt-prediction"),
                        Some(json!({ "prediction_id": prediction_id, "reason": reason })),
                    );
                });
            }
            UiCmd::FetchContextItemRequest(_, id, agent_id, item_id) => {
                match http.request(
                    "GET",
                    &format!(
                        "/api/v1/sessions/{id}/context/items/{}?agent_id={agent_id}",
                        url_escape_segment(&item_id)
                    ),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::ContextItemDetail(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "上下文条目加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpRefresh(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/mcp/servers"), None) {
                    Ok(data) => {
                        let rows = data
                            .get("servers")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|sr| SessionMcpRow {
                                        name: sr.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        transport: sr
                                            .get("transport")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        status: sr.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                                        tool_count: sr.get("tool_count").and_then(Value::as_i64).unwrap_or(0),
                                        error: sr.get("error").and_then(Value::as_str).unwrap_or("").to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::SessionMcpList(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话 MCP 加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpDetail(id, name) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/sessions/{id}/mcp/servers/{}", url_escape_segment(&name)),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::SessionMcpDetail(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "会话 MCP 详情失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SessionMcpReconnect(id, name) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/mcp/servers/{}:reconnect", url_escape_segment(&name)),
                    Some(json!({})),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("MCP 已重连".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "MCP 重连失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FeedbackUpdate(feedback_id, body) => {
                let http = http.clone();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    match crate::apps::desktop::src::renderer::lib::feedbackReceipt::update_native_feedback(&http, feedback_id, body) {
                        Ok(()) => { let _ = tx.send(BackendMsg::Status("反馈已更新".into())); }
                        Err(error) => { let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "更新反馈失败: {e}", &[("e", error)]))); }
                    }
                });
            }
            UiCmd::FeedbackUploadSession(feedback_id, session_id) => {
                let http = http.clone();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{upload_native_feedback_attachments, FeedbackAttachment};
                    if let Err(error) = upload_native_feedback_attachments(&http, feedback_id, vec![FeedbackAttachment::Session { session_id }]) {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "上传会话附件失败: {e}", &[("e", error)])));
                    }
                });
            }
            UiCmd::FeedbackUploadFile(feedback_id, kind, path) => {
                let http = http.clone();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{upload_native_feedback_attachments, FeedbackAttachment};
                    let result = (|| {
                        if kind != "media" && kind != "diagnostics" { return Err("Unsupported feedback attachment kind".to_string()); }
                        let size = std::fs::metadata(&path).map_err(|error| error.to_string())?.len();
                        let mime = crate::apps::desktop::src::renderer::components::feedback::feedbackMedia::native_feedback_mime(&path);
                        if kind == "media" && !(mime.starts_with("image/") || mime.starts_with("video/")) { return Err("Unsupported feedback media attachment type".to_string()); }
                        if size == 0 { return Err("Feedback attachment is empty".to_string()); }
                        if size > 100 * 1024 * 1024 || kind == "media" && mime.starts_with("image/") && size > 10 * 1024 * 1024 { return Err("Feedback attachment is too large".to_string()); }
                        let name = Path::new(&path).file_name().ok_or("Feedback attachment has no file name")?.to_string_lossy().into_owned();
                        let file = std::fs::File::open(&path).map_err(|error| error.to_string())?;
                        let mut bytes = Vec::with_capacity(size as usize);
                        std::io::Read::read_to_end(&mut std::io::Read::take(file, size.saturating_add(1)), &mut bytes).map_err(|error| error.to_string())?;
                        if bytes.len() as u64 != size { return Err("Feedback attachment changed while reading".to_string()); }
                        let attachment = if kind == "diagnostics" { FeedbackAttachment::DiagnosticsFile { name, bytes } } else { FeedbackAttachment::Media { name, mime: mime.into(), bytes } };
                        upload_native_feedback_attachments(&http, feedback_id, vec![attachment])
                    })();
                    if let Err(error) = result { let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "上传反馈附件失败: {e}", &[("e", error)]))); }
                });
            }
            UiCmd::TurnFeedback(request) => {
                let http = http.clone();
                let tx = tx.raw();
                let locale = initial_locale();
                std::thread::spawn(move || {
                    use crate::apps::desktop::src::renderer::lib::feedbackReceipt::{cancel_native_feedback_receipt, submit_native_feedback_with_identity, update_native_feedback};
                    let mut previous_cancelled = false;
                    let result = (|| -> Result<Option<i64>, String> {
                        request.cancel.cancellation().check()?;
                        let NativeFeedbackTarget::Turn { session_id, turn_id, reply_id } = &request.target else {
                            return Err("Invalid turn feedback target".to_string());
                        };
                        if http.host_router.ownerOf(session_id) != request.host_id { return Err("Feedback session owner changed".to_string()); }
                        match &request.action {
                            NativeFeedbackAction::Rating { previous_id, cancel_only } => {
                                if let Some(feedback_id) = previous_id {
                                    let cancel_http = http.clone();
                                    let feedback_id = *feedback_id;
                                    let _cancellation = request.cancel.on_abort(Arc::new(move || cancel_native_feedback_receipt(&cancel_http, feedback_id)));
                                    update_native_feedback(&http, feedback_id, json!({ "kind": "cancel" }))?;
                                    previous_cancelled = true;
                                }
                                request.cancel.cancellation().check()?;
                                if *cancel_only { return Ok(None); }
                                let body = json!({ "kind": "turn", "session_id": session_id, "turn_id": turn_id,
                                    "reply_id": reply_id, "rating": request.rating, "client": "desktop" });
                                submit_native_feedback_with_identity(http.clone(), body, Vec::new(), Some(session_id.clone()), false, locale, request.cancel.clone())
                                    .map(|(id, _)| Some(id))
                            }
                            NativeFeedbackAction::Details { feedback_id, body } => {
                                let cancel_http = http.clone();
                                let feedback_id = *feedback_id;
                                let _cancellation = request.cancel.on_abort(Arc::new(move || cancel_native_feedback_receipt(&cancel_http, feedback_id)));
                                update_native_feedback(&http, feedback_id, body.clone())?;
                                request.cancel.cancellation().check()?;
                                Ok(None)
                            }
                            NativeFeedbackAction::Global => Err("Invalid turn feedback action".to_string()),
                        }
                    })();
                    match result {
                        Ok(Some(id)) => { request.bind_receipt(&http, id); let _ = tx.send(BackendMsg::FeedbackCreated(request, id)); }
                        Ok(None) => {
                            let cancelled = matches!(request.action, NativeFeedbackAction::Rating { cancel_only: true, .. });
                            if let NativeFeedbackAction::Details { feedback_id, .. } = &request.action { request.bind_receipt(&http, *feedback_id); }
                            let _ = tx.send(BackendMsg::FeedbackUpdated(request, cancelled));
                        }
                        Err(error) => {
                            let previous_id = match &request.action {
                                NativeFeedbackAction::Details { feedback_id, .. } => Some(*feedback_id),
                                NativeFeedbackAction::Rating { previous_id, .. } if !previous_cancelled => *previous_id,
                                _ => None,
                            };
                            if let Some(id) = previous_id { request.bind_receipt(&http, id); }
                            let _ = tx.send(BackendMsg::FeedbackFailed(request, previous_cancelled, error));
                        }
                    }
                });
            }
            UiCmd::SetAgentConfig(id, agent_config) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "配置更新失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalAndPrompt(id, objective, attachments, skills, swarm, tower, criterion) => {
                let mut agent_config = json!({ "goal_objective": objective.clone(), "plan_mode": false });
                if let Some(crit) = criterion {
                    agent_config["goal_completion_criterion"] = Value::String(crit);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        submit_prompt(&http, &id, &objective, &attachments, &skills, swarm, tower, &tx, 1, None);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "目标设定失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchMeta => {
                match http.request("GET", "/api/v1/meta", None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::MetaInfo(data));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::FetchPluginCommands => {
                match http.request("GET", "/api/v1/plugins/commands", None) {
                    Ok(data) => {
                        let rows = data
                            .get("commands")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|c| {
                                        (
                                            c.get("pluginId").or_else(|| c.get("plugin_id")).and_then(Value::as_str).unwrap_or("").to_string(),
                                            c.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                            c.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
                                        )
                                    })
                                    .filter(|(pid, name, _)| !pid.is_empty() && !name.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::PluginCommands(rows));
                    }
                    Err(_) => {}
                }
            }
            UiCmd::ActivatePluginCommand(id, plugin_id, command_name, args) => {
                let mut body = json!({ "plugin_id": plugin_id, "command_name": command_name });
                if let Some(args) = args {
                    if !args.is_empty() {
                        body["args"] = Value::String(args);
                    }
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/plugin-commands:activate"),
                    Some(body),
                ) {
                    Ok(_) => {
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.pluginCommand.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::ActivateSkill(id, name, path, args) => {
                let retry_path = path.clone();
                let retry_args = args.clone();
                let mut body = json!({ "prompt_id": promptId::newPromptId() });
                if !path.is_empty() {
                    body["path"] = Value::String(path);
                }
                if let Some(args) = args {
                    let args = resolve_session_references_http(&http, &args);
                    if !args.is_empty() {
                        body["args"] = Value::String(args);
                    }
                }
                match http.request_detailed_retry(
                    "POST",
                    &format!("/api/v1/sessions/{id}/skills/{}:activate", url_escape_segment(&name)),
                    Some(body),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("技能已激活".into()));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::ActivateSkill {
                                    id,
                                    name,
                                    path: retry_path,
                                    args: retry_args,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "技能激活失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::OperationRestore(id, target_id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/operations:restore"),
                    Some(json!({ "target_id": target_id })),
                ) {
                    Ok(data) => {
                        if let Some(op) = data.get("operation") {
                            let description = op.get("description").and_then(Value::as_str).unwrap_or("");
                            let op_id = op.get("id").and_then(Value::as_str).unwrap_or("");
                            if !op_id.is_empty() {
                                let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.done").replace("{description}", description).replace("{id}", op_id)));
                            }
                        }
                        if let Ok(rows) = fetch_operation_rows(&http, &id) {
                            let _ = tx.send(BackendMsg::Operations(rows));
                        }
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.operation.failed").replace("{message}", &e)));
                    }
                }
            }
            UiCmd::AddWorkspaceDir(workspace_id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/workspaces/{workspace_id}/add-dir"),
                    Some(json!({ "path": path, "persist": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目录已添加".into()));
                        if let Ok(data) = fetch_settings_section(&http, "workspaces", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("workspaces".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::LocalPrefsSet(section, file, value) => {
                let safe_file = Path::new(&file)
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "desktop-prefs.json".to_string());
                const ALLOWED_PREF_FILES: [&str; 3] = [
                    "desktop-prefs.json",
                    "browser-prefs.json",
                    "shortcut-overrides.json",
                ];
                if !ALLOWED_PREF_FILES.contains(&safe_file.as_str()) {
                    let _ = tx.send(BackendMsg::SettingsFailed(
                        section,
                        tr_fmt_named(initial_locale(), "偏好文件名不在允许列表内: {safe_file}", &[("safe_file", (safe_file).to_string())]),
                    ));
                    continue;
                }
                let dest = kimi_home().join(&safe_file);
                let write_result = write_json_atomic(&dest, &value);
                match write_result {
                    Ok(_) => {
                        let http_fetch = http.clone();
                        let current_fetch = current.clone();
                        let tx_fetch = tx.clone();
                        std::thread::spawn(move || {
                            match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                                Ok(data) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                                }
                                Err(e) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                                }
                            }
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SettingsFailed(section, e));
                    }
                }
            }
            UiCmd::FsList(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:list"),
                    Some(json!({
                        "path": path,
                        "depth": 1,
                        "limit": 500,
                        "show_hidden": true,
                        "follow_gitignore": true,
                        "allow_external_symlinks": true,
                        "include_git_status": true,
                    })),
                ) {
                    Ok(data) => {
                        let rows = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|e| FileEntry {
                                        name: e.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        path: PathBuf::from(
                                            e.get("path").and_then(Value::as_str).unwrap_or(""),
                                        ),
                                        is_dir: e.get("kind").and_then(Value::as_str) == Some("directory"),
                                        size: e.get("size").and_then(Value::as_u64),
                                        git_status: e
                                            .get("git_status")
                                            .and_then(Value::as_str)
                                            .map(|s| s.to_string()),
                                        child_count: e.get("child_count").and_then(Value::as_u64),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let truncated = data.get("truncated").and_then(Value::as_bool).unwrap_or(false);
                        let _ = tx.send(BackendMsg::FsListData(path, rows, truncated));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "fs:list 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsRead(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:read"),
                    Some(json!({ "path": path, "offset": 0, "length": 1048576, "encoding": "auto" })),
                ) {
                    Ok(data) => {
                        let content = data.get("content").and_then(Value::as_str).unwrap_or("").to_string();
                        let encoding = data.get("encoding").and_then(Value::as_str).unwrap_or("utf-8").to_string();
                        let mime = data.get("mime").and_then(Value::as_str).unwrap_or("").to_string();
                        let is_binary = data.get("is_binary").and_then(Value::as_bool).unwrap_or(false);
                        let size = data.get("size").and_then(Value::as_u64).unwrap_or(0);
                        let truncated = data.get("truncated").and_then(Value::as_bool).unwrap_or(false);
                        let _ = tx.send(BackendMsg::FsPreviewData(path, content, encoding, mime, is_binary, size, truncated));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "读取文件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsSearch(root, query) => {
                match http.request(
                    "POST",
                    "/api/v1/workspace/fs:search",
                    Some(json!({ "workspace": root, "query": query, "limit": 50 })),
                ) {
                    Ok(data) => {
                        let hits = data
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|h| (
                                        h.get("path").and_then(Value::as_str).unwrap_or("").to_string(),
                                        h.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        h.get("kind").and_then(Value::as_str).unwrap_or("").to_string(),
                                    ))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::FsSearchHits(hits));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "文件搜索失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsGrep(id, pattern) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:grep"),
                    Some(json!({ "pattern": pattern })),
                ) {
                    Ok(data) => {
                        let mut rows: Vec<(String, i64, String)> = Vec::new();
                        if let Some(files) = data.get("files").and_then(Value::as_array) {
                            for f in files {
                                let path = f.get("path").and_then(Value::as_str).unwrap_or("").to_string();
                                if let Some(matches) = f.get("matches").and_then(Value::as_array) {
                                    for m in matches {
                                        rows.push((
                                            path.clone(),
                                            m.get("line").and_then(Value::as_i64).unwrap_or(0),
                                            m.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                                        ));
                                    }
                                }
                            }
                        }
                        let _ = tx.send(BackendMsg::FsGrepHits(rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "grep 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshGitStatus(id, root) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:git_status"),
                    Some(json!({})),
                ) {
                    Ok(data) => {
                        let branch = data.get("branch").and_then(Value::as_str).unwrap_or("").to_string();
                        let ahead = data.get("ahead").and_then(Value::as_i64).unwrap_or(0);
                        let behind = data.get("behind").and_then(Value::as_i64).unwrap_or(0);
                        let additions = data.get("additions").and_then(Value::as_i64).unwrap_or(0);
                        let deletions = data.get("deletions").and_then(Value::as_i64).unwrap_or(0);
                        let mut rows: Vec<ChangeRow> = data
                            .get("entries")
                            .and_then(Value::as_object)
                            .map(|obj| {
                                obj.iter()
                                    .map(|(path, status)| ChangeRow {
                                        status: git_status_code(status.as_str().unwrap_or("")),
                                        path: path.clone(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        rows.sort_by(|a, b| a.path.cmp(&b.path));
                        let _ = tx.send(BackendMsg::GitStatusData(
                            branch, ahead, behind, additions, deletions, rows,
                        ));
                        if let Ok(pr_data) = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/fs:pull_request:batch"),
                            Some(json!({ "roots": [root.clone()] })),
                        ) {
                            if let Some(results) =
                                pr_data.get("results").and_then(Value::as_object)
                            {
                                if let Some(pr) = results.get(&root) {
                                    if pr.is_null() {
                                        let _ = tx.send(BackendMsg::PullRequestData(
                                            String::new(),
                                            String::new(),
                                        ));
                                    } else if let Some(pr_obj) = pr.as_object() {
                                        let number =
                                            pr_obj.get("number").and_then(Value::as_i64).unwrap_or(0);
                                        let state = pr_obj
                                            .get("state")
                                            .and_then(Value::as_str)
                                            .unwrap_or("");
                                        let url = pr_obj
                                            .get("url")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string();
                                        let _ = tx.send(BackendMsg::PullRequestData(
                                            format!("PR #{number} · {state}"),
                                            url,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "git 状态失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsDiff(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:diff"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(data) => {
                        let text = data.get("diff").and_then(Value::as_str).unwrap_or("").to_string();
                        let _ = tx.send(BackendMsg::ChangeDiff(path, text));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::FsFailed(tr_fmt_named(initial_locale(), "diff 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsOpen(id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:open"),
                        Some(json!({ "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已打开文件".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "打开文件失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::FsReveal(id, path) => {
                if http.host_router.localSessionBlocked(&id) {
                    let _ =
                        tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "该操作不适用于远程主机上的项目（{host}）", &[("host", http.host_router.ownerOf(&id).unwrap_or_default())])));
                } else {
                    match http.request(
                        "POST",
                        &format!("/api/v1/sessions/{id}/fs:reveal"),
                        Some(json!({ "path": path })),
                    ) {
                        Ok(_) => {
                            let _ = tx.send(BackendMsg::Status("已在资源管理器中显示".into()));
                        }
                        Err(e) => {
                            let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "定位失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::FsMkdir(id, path) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/fs:mkdir"),
                    Some(json!({ "path": path })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("目录已创建".into()));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "创建目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::TurnDiffFetch(id, turn_number, path) => {
                let fetch_phase = |phase: &str| -> Result<String, String> {
                    match http.request(
                        "GET",
                        &format!(
                            "/api/v1/sessions/{}/file-history/content?turn_number={}&phase={}&path={}",
                            url_escape_segment(&id),
                            turn_number,
                            phase,
                            url_escape_segment(&path)
                        ),
                        None,
                    ) {
                        Ok(data) => Ok(data
                            .get("content")
                            .and_then(|c| c.get("content"))
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string()),
                        Err(e) => Err(e),
                    }
                };
                match (fetch_phase("start"), fetch_phase("end")) {
                    (Ok(start), Ok(end)) => {
                        let _ = tx.send(BackendMsg::TurnDiffData(path, start, end));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        let _ = tx.send(BackendMsg::Failed(format!(
                            "回合文件内容加载失败: {e}"
                        )));
                    }
                }
            }
            UiCmd::FsBrowse(path) => {
                let url = match &path {
                    Some(p) if !p.is_empty() => {
                        format!("/api/v1/fs:browse?path={}", url_escape_segment(p))
                    }
                    _ => "/api/v1/fs:browse".to_string(),
                };
                match http.request("GET", &url, None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::FsBrowseData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "浏览目录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsHome => {
                match http.request("GET", "/api/v1/fs:home", None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::FsHomeData(data));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "主目录加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsReadHost(path) => {
                match http.request_raw(
                    "GET",
                    &format!("/api/v1/fs:content?path={}", url_escape_segment(&path)),
                    &[],
                    &[],
                ) {
                    Ok((200, _headers, bytes)) => {
                        let text = String::from_utf8_lossy(&bytes).to_string();
                        let revision = {
                            use sha2::Digest as _;
                            let digest = sha2::Sha256::digest(&bytes);
                            digest.iter().map(|b| format!("{b:02x}")).collect::<String>()
                        };
                        let _ = tx.send(BackendMsg::HostFileContent(path, text, revision));
                    }
                    Ok((404, _headers, _bytes)) => {
                        let _ = tx.send(BackendMsg::HostFileContent(path, String::new(), String::new()));
                    }
                    Ok((status, _headers, _bytes)) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "读取主机文件失败: HTTP {status}", &[("status", (status).to_string())])));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "读取主机文件失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FsWriteHost(path, text, revision) => {
                let url = format!(
                    "/api/v1/fs:content?path={}&revision={}",
                    url_escape_segment(&path),
                    url_escape_segment(if revision.is_empty() { "missing" } else { &revision })
                );
                match http.request_raw("PUT", &url, &[("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())], text.as_bytes()) {
                    Ok((status, headers, bytes)) if status == 200 => {
                        fn find_revision(v: &Value) -> Option<String> {
                            match v {
                                Value::Object(obj) => {
                                    if let Some(r) = obj.get("revision").and_then(Value::as_str) {
                                        return Some(r.to_string());
                                    }
                                    obj.values().find_map(find_revision)
                                }
                                Value::Array(arr) => arr.iter().find_map(find_revision),
                                _ => None,
                            }
                        }
                        let _ = headers;
                        let revision = serde_json::from_slice::<Value>(&bytes)
                            .ok()
                            .and_then(|v| find_revision(&v))
                            .filter(|r| !r.is_empty() && r != "missing")
                            .unwrap_or_default();
                        let saved_text = text.replace("\r\n", "\n").replace('\r', "\n");
                        let _ = tx.send(BackendMsg::HostFileSaved(revision, saved_text));
                        let _ = tx.send(BackendMsg::Status("文件已保存".into()));
                    }
                    Ok((status, _, _)) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "保存失败: HTTP {status}（内容可能已变更，请重新打开）", &[("status", (status).to_string())])));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "保存失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CopyProviders(id) => {
                let http_copy = http.clone();
                let tx_copy = tx.clone();
                std::thread::spawn(move || {
                    match http_copy.request_timeout(
                        "POST",
                        "/api/v1/hosts:copy-providers",
                        Some(json!({ "id": id })),
                        190,
                    ) {
                        Ok(data) => {
                            let n = data
                                .get("providers")
                                .and_then(Value::as_array)
                                .map(|a| a.len())
                                .unwrap_or(0);
                            let _ = tx_copy.send(BackendMsg::Status(format!(
                                "已复制 {n} 个提供商到主机"
                            )));
                            if let Ok(fetched) = fetch_settings_section(&http_copy, "hosts", &None) {
                                let _ = tx_copy.send(BackendMsg::SettingsData("hosts".to_string(), fetched));
                            }
                        }
                        Err(e) => {
                            let _ = tx_copy.send(BackendMsg::Failed(format!("复制提供商失败: {e}")));
                        }
                    }
                });
            }
            UiCmd::SuperEvalsFetch(decision) => {
                let http_ev = http.clone();
                let tx_ev = tx.clone();
                std::thread::spawn(move || {
                    let path = if decision == "all" || decision.is_empty() {
                        "/api/v1/superagent/evaluations?limit=20".to_string()
                    } else {
                        format!("/api/v1/superagent/evaluations?decision={decision}&limit=20")
                    };
                    match http_ev.request("GET", &path, None) {
                        Ok(data) => {
                            let _ = tx_ev.send(BackendMsg::SuperEvals(data));
                        }
                        Err(e) => {
                            let _ = tx_ev.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "评估加载失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                });
            }
            UiCmd::WorkspaceSkillsFetch(workspace_id) => {
                match http.request(
                    "GET",
                    &format!("/api/v1/workspaces/{workspace_id}/skills"),
                    None,
                ) {
                    Ok(data) => {
                        let rows = data
                            .get("skills")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .map(|sk| WsSkillRow {
                                        name: sk.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
                                        description: sk
                                            .get("description")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                        source: sk.get("source").and_then(Value::as_str).unwrap_or("").to_string(),
                                        workspace_dir: sk
                                            .get("workspace_dir")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .to_string(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        let _ = tx.send(BackendMsg::WorkspaceSkills(workspace_id, rows));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "工作区技能加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchWorkspaceTrust(request) => {
                let http_t = http.clone();
                let tx_t = tx.clone();
                std::thread::spawn(move || {
                    let reply = execute_workspace_trust(&http_t, request, None);
                    let _ = tx_t.send(BackendMsg::WorkspaceTrust(reply));
                });
            }
            UiCmd::SetWorkspaceTrust(request, trusted) => {
                let http_t = http.clone();
                let tx_t = tx.clone();
                std::thread::spawn(move || {
                    let reply = execute_workspace_trust(&http_t, request, Some(trusted));
                    let _ = tx_t.send(BackendMsg::WorkspaceTrust(reply));
                });
            }
            UiCmd::RemoteSetEnabled(enabled) => {
                match http.request_detailed(
                    "POST",
                    "/api/v1/remote-control",
                    Some(json!({ "enabled": enabled })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(if enabled {
                            "远程控制已启用".into()
                        } else {
                            "远程控制已禁用".into()
                        }));
                        if let Ok(data) = fetch_settings_section(&http, "remote", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("remote".to_string(), data));
                        }
                    }
                    Err((code, msg, details)) => {
                        if enabled
                            && code == 40928
                            && details.get("device_id").and_then(Value::as_str).is_some()
                        {
                            let _ = tx.send(BackendMsg::RemoteConflict(details));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "远程控制切换失败: {msg}", &[("msg", (msg).to_string())])));
                        }
                    }
                }
            }
            UiCmd::RemoteTakeover(device_id) => {
                if let Err(e) = http.request(
                    "POST",
                    &format!(
                        "/api/v1/remote-control/devices/{}/deactivate",
                        url_escape_segment(&device_id)
                    ),
                    Some(json!({})),
                ) {
                    let _ = tx.send(BackendMsg::Failed(format!(
                        "接管失败：旧设备解绑未成功，未启用远程控制: {e}"
                    )));
                    continue;
                }
                match http.request(
                    "POST",
                    "/api/v1/remote-control",
                    Some(json!({ "enabled": true })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("已接管远程控制".into()));
                        if let Ok(data) = fetch_settings_section(&http, "remote", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("remote".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "接管失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::BrowserClearRecords(kind) => {
                let key = if kind == "history" {
                    "browserHistory"
                } else {
                    "browserDownloads"
                };
                let result = (|| -> Result<(), String> {
                    let path = electron_ui_state_path().ok_or("找不到 Electron userData 路径")?;
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    if let Some(obj) = v.as_object_mut() {
                        obj.insert(key.to_string(), json!([]));
                    }
                    write_json_atomic(&path, &v)
                })();
                match result {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("浏览器记录已清除".into()));
                        if let Ok(data) = fetch_settings_section(&http, "browser", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("browser".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "清除浏览器记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::BrowserRemoveDownload(download_id) => {
                let result = (|| -> Result<(), String> {
                    let path = electron_ui_state_path().ok_or("找不到 Electron userData 路径")?;
                    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    let mut v: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
                    if let Some(arr) = v
                        .get_mut("browserDownloads")
                        .and_then(Value::as_array_mut)
                    {
                        arr.retain(|d| d.get("id").and_then(Value::as_str) != Some(download_id.as_str()));
                    }
                    write_json_atomic(&path, &v)
                })();
                match result {
                    Ok(_) => {
                        if let Ok(data) = fetch_settings_section(&http, "browser", &current) {
                            let _ = tx.send(BackendMsg::SettingsData("browser".to_string(), data));
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移除下载记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::FetchProviderModels(prov_type, base_url, api_key, fetch_gen) => {
                let tx_fm = tx.clone();
                std::thread::spawn(move || {
                    let build_candidates = |base: &str, ty: &str| -> Vec<String> {
                        let trimmed = base.trim().trim_end_matches('/');
                        if trimmed.is_empty() || ty == "vertexai" {
                            return Vec::new();
                        }
                        if ty == "google-genai" {
                            return vec![format!("{trimmed}/v1beta/models")];
                        }
                        let last = trimmed.rsplit('/').next().unwrap_or("");
                        let has_version = last.len() >= 2
                            && last.starts_with('v')
                            && last[1..].chars().all(|c| c.is_ascii_digit());
                        if has_version {
                            let mut v = vec![format!("{trimmed}/models")];
                            if !trimmed.ends_with("/v1") {
                                v.push(format!("{trimmed}/v1/models"));
                            }
                            v
                        } else {
                            vec![format!("{trimmed}/v1/models")]
                        }
                    };
                    let candidates = build_candidates(&base_url, &prov_type);
                    let mut fetched: Vec<String> = Vec::new();
                    let mut last_err = String::new();
                    let url_allowed = |url: &str| -> bool {
                        if let Some(rest) = url.strip_prefix("https://") {
                            !rest.is_empty()
                        } else if let Some(rest) = url.strip_prefix("http://") {
                            let host = rest.split('/').next().unwrap_or("");
                            host == "localhost" || host.starts_with("127.0.0.1") || host == "[::1]"
                        } else {
                            false
                        }
                    };
                    match reqwest::blocking::Client::builder()
                        .timeout(std::time::Duration::from_secs(15))
                        .redirect(reqwest::redirect::Policy::none())
                        .build()
                    {
                        Ok(client) => {
                            for url in &candidates {
                                if !url_allowed(url) {
                                    last_err = format!(
                                        "拒绝非 https 模型地址（http 仅限本机）: {url}"
                                    );
                                    continue;
                                }
                                let mut req = client.get(url);
                                if prov_type == "anthropic" {
                                    if !api_key.is_empty() {
                                        req = req.header("x-api-key", &api_key);
                                    }
                                    req = req.header("anthropic-version", "2023-06-01");
                                } else if prov_type == "google-genai" {
                                    if !api_key.is_empty() {
                                        req = req.header("x-goog-api-key", &api_key);
                                    }
                                } else if !api_key.is_empty() {
                                    req = req.bearer_auth(&api_key);
                                }
                                match req.send() {
                                    Ok(resp) => {
                                        let status = resp.status().as_u16();
                                        if status == 200 {
                                            if let Ok(v) = resp.json::<Value>() {
                                                if let Some(arr) = v
                                                    .get("data")
                                                    .or_else(|| v.get("models"))
                                                    .and_then(Value::as_array)
                                                {
                                                    for m in arr {
                                                        if let Some(id) = m
                                                            .get("id")
                                                            .and_then(Value::as_str)
                                                            .or_else(|| m.get("name").and_then(Value::as_str))
                                                        {
                                                            let clean =
                                                                id.strip_prefix("models/")
                                                                    .unwrap_or(id)
                                                                    .to_string();
                                                            if !clean.is_empty()
                                                                && !fetched.contains(&clean)
                                                            {
                                                                fetched.push(clean);
                                                            }
                                                        }
                                                    }
                                                }
                                                break;
                                            }
                                        } else {
                                            last_err = format!("HTTP {status}");
                                        }
                                    }
                                    Err(e) => {
                                        last_err = format!("{e}");
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            last_err = format!("{e}");
                        }
                    }
                    if fetched.is_empty() {
                        let _ = tx_fm.send(BackendMsg::Status(if last_err.is_empty() {
                            "拉取模型列表失败: 无可用地址".into()
                        } else {
                            tr_fmt_named(initial_locale(), "拉取模型列表失败: {last_err}", &[("last_err", (last_err).to_string())])
                        }));
                    } else {
                        let _ = tx_fm.send(BackendMsg::FetchedProviderModels(fetched, fetch_gen));
                    }
                });
            }
            UiCmd::SettingsFetch(section) => {
                if section == "sessionAdmin" {
                    let _ = tx.raw().send(BackendMsg::SettingsData(section, json!({})));
                    continue;
                }
                // Fetch on a side thread: some upstream-backed sections
                // (oauth userinfo/usage) can take tens of seconds and must
                // not block the backend command loop.
                let http_fetch = http.clone();
                let current_fetch = current.clone();
                let tx_fetch = tx.clone();
                std::thread::spawn(move || {
                    match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                        Ok(data) => {
                            let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                        }
                        Err(e) => {
                            let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                        }
                    }
                });
            }
            UiCmd::SettingsAction(section, method, path, body) => {
                let method_ok = matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE");
                let path_ok = path.starts_with("/api/v1/")
                    && !path.contains(['\r', '\n', ' ']);
                if !method_ok || !path_ok {
                    let _ = tx.send(BackendMsg::SettingsFailed(
                        section,
                        tr_fmt_named(initial_locale(), "设置请求被拒绝（method/path 不在允许范围）: {method} {path}", &[("method", (method).to_string()), ("path", (path).to_string())]),
                    ));
                    continue;
                }
                match if path == "/api/v1/oauth/region" {
                    http.request_timeout(&method, &path, body, 5)
                } else {
                    http.request(&method, &path, body)
                } {
                    Ok(result) => {
                        let _ = tx.send(BackendMsg::Status("设置已更新".into()));
                        let _ = tx.send(BackendMsg::SettingsActionResult(section.clone(), result));
                        let http_fetch = http.clone();
                        let current_fetch = current.clone();
                        let tx_fetch = tx.clone();
                        std::thread::spawn(move || {
                            match fetch_settings_section(&http_fetch, &section, &current_fetch) {
                                Ok(data) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsData(section, data));
                                }
                                Err(e) => {
                                    let _ = tx_fetch.send(BackendMsg::SettingsFailed(section, e));
                                }
                            }
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::SettingsFailed(
                            section,
                            tr_fmt_named(initial_locale(), "{method} {path} 失败: {e}", &[("method", (method).to_string()), ("path", (path).to_string()), ("e", (e).to_string())]),
                        ));
                    }
                }
            }
            UiCmd::RefreshContextRequest(_, id, agent_id, roles, offset, count, append) => {
                match fetch_context_data(&http, &id, &agent_id, &roles, offset, count) {
                    Ok((summary, tools, rows, total, has_more)) => {
                        let _ = tx.send(BackendMsg::ContextData(summary, tools, rows, total, has_more, append));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ContextFailed(tr_fmt_named(initial_locale(), "上下文加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::CompactSession(id, instruction) => {
                let retry_instruction = instruction.clone();
                let body = if instruction.trim().is_empty() {
                    json!({})
                } else {
                    json!({ "instruction": instruction })
                };
                let path = format!("/api/v1/sessions/{id}:compact");
                match http.request_detailed_retry("POST", &path, Some(body)) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Compact {
                                    id,
                                    instruction: retry_instruction,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "压缩失败: {e}", &[("e", (e).to_string())])));
                        }
                    }
                }
            }
            UiCmd::CompactQueued(id, instruction, retries, enqueued_at) => {
                let retry_instruction = instruction.clone();
                let body = if instruction.trim().is_empty() {
                    json!({})
                } else {
                    json!({ "instruction": instruction })
                };
                let path = format!("/api/v1/sessions/{id}:compact");
                match http.request_detailed_retry("POST", &path, Some(body)) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("压缩已提交…".into()));
                        if let Ok(page) = fetch_reconcile_message(&http, &id, "main") {
                            let _ = tx.send(page);
                        }
                    }
                    Err((code, msg, details)) => {
                        if code == SESSION_OCCUPIED_CODE {
                            let _ = tx.send(BackendMsg::OccupiedBlocked(OccupiedPending {
                                session_id: id.clone(),
                                holder_display: occupied_holder_display(&details),
                                stage: 1,
                                retry: OccupiedRetry::Compact {
                                    id,
                                    instruction: retry_instruction,
                                },
                            }));
                        } else {
                            let e = detailed_error_string(code, &msg);
                            let _ = tx.send(BackendMsg::CompactQueuedFailed(id, retry_instruction, retries, enqueued_at, e));
                        }
                    }
                }
            }
            UiCmd::GoalQueueRefresh(id) => {
                match http.request("GET", &format!("/api/v1/sessions/{id}/goal-queue"), None) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Status(tr_fmt_named(initial_locale(), "目标队列加载失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueAdd(id, objective, criterion) => {
                let mut queue_body = json!({ "objective": objective });
                if let Some(crit) = criterion {
                    queue_body["completion_criterion"] = Value::String(crit);
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue"),
                    Some(queue_body),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "添加目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueRemove(id, goal_id) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}"),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(format!("删除目标失败: {e}")));
                    }
                }
            }
            UiCmd::GoalQueueMove(id, goal_id, direction) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}:move"),
                    Some(json!({ "direction": direction })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "移动目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueueEdit(id, goal_id, objective, criterion) => {
                match http.request(
                    "PATCH",
                    &format!("/api/v1/sessions/{id}/goal-queue/{goal_id}"),
                    Some(json!({ "objective": objective, "completion_criterion": criterion })),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "编辑目标失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::GoalQueuePromoteSet(id, next) => {
                let mut agent_config = json!({ "goal_objective": next.objective.clone(), "plan_mode": false });
                if !next.completion_criterion.is_empty() {
                    agent_config["goal_completion_criterion"] = Value::String(next.completion_criterion.clone());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": agent_config })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::GoalPromoteSetOk(next));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::GoalPromoteDone);
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.promoteFailed").replace("{e}", &e)));
                    }
                }
            }
            UiCmd::GoalQueuePromoteRemove(id, next) => {
                match http.request(
                    "DELETE",
                    &format!("/api/v1/sessions/{id}/goal-queue/{}", next.id),
                    None,
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalPromoteRemoved(next, parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = http.request(
                            "POST",
                            &format!("/api/v1/sessions/{id}/profile"),
                            Some(json!({ "agent_config": { "goal_control": "cancel" } })),
                        );
                        let _ = tx.send(BackendMsg::GoalPromoteDone);
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.promoteFailed").replace("{e}", &e)));
                    }
                }
            }
            UiCmd::GoalQueuePromoteRollback(id, next) => {
                let mut restore_body = json!({
                    "id": next.id,
                    "objective": next.objective,
                    "created_at": next.created_at,
                    "updated_at": next.updated_at,
                });
                if !next.completion_criterion.is_empty() {
                    restore_body["completion_criterion"] = Value::String(next.completion_criterion.clone());
                }
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/goal-queue::restore"),
                    Some(restore_body),
                ) {
                    Ok(data) => {
                        let _ = tx.send(BackendMsg::GoalQueue(parse_goal_rows(&data)));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(t(initial_locale(), "goalQueue.restoreFailed").replace("{e}", &e)));
                    }
                }
                let _ = http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "goal_control": "cancel" } })),
                );
                let _ = tx.send(BackendMsg::GoalPromoteDone);
            }
            UiCmd::GoalQueuePromotePrompt(id, objective) => {
                submit_prompt(&http, &id, &objective, &[], &[], false, false, &tx, 1, None);
            }
            UiCmd::LoadOlder(id, before_ordinal) => {
                match fetch_older_page(&http, &id, before_ordinal) {
                    Ok(page) => {
                        let _ = tx.send(BackendMsg::OlderPage(page, id));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::OlderFailed(tr_fmt_named(initial_locale(), "加载更早记录失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RefreshChanges(root) => {
                match git_status_rows(&root) {
                    Ok(rows) => {
                        let _ = tx.send(BackendMsg::Changes(rows, root, None));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Changes(Vec::new(), root, Some(e)));
                    }
                }
            }
            UiCmd::ChangeDiff(root, path) => {
                match git_file_diff(&root, &path) {
                    Ok(text) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, text));
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::ChangeDiff(path, tr_fmt_named(initial_locale(), "diff 失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ArchiveSession(id) => {
                match archive_session(&http, &id) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({ "succeeded": 1, "failed": 0 }), "归档")));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "归档失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::RestoreSession(id) => {
                match restore_session(&http, &id) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status(batch_result_status(&json!({ "succeeded": 1, "failed": 0 }), "恢复")));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "恢复失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ForkSession(id) => {
                match http.request_timeout("POST", &format!("/api/v1/sessions/{id}:fork"), Some(json!({})), 300) {
                    Ok(data) => {
                        if let Some(new_id) =
                            data.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| s.to_string())
                        {
                            navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &new_id);
                            let tx = SessionBackendSender::session(&tx.raw(), &new_id, "main");
                            let _ = tx.send(BackendMsg::Status("已分叉".into()));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(
                                "分叉响应缺少新会话 id，未切换当前会话".into(),
                            ));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "分叉失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ForkSessionFrom(id, turn_index) => {
                match http.request_timeout(
                    "POST",
                    &format!("/api/v1/sessions/{id}:fork"),
                    Some(json!({ "turn_index": turn_index })),
                    300,
                ) {
                    Ok(data) => {
                        if let Some(new_id) =
                            data.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|x| x.to_string())
                        {
                            navigate_created_session(&http, &mut current, &ws_generation, &tx, navigation.as_ref(), &new_id);
                            let tx = SessionBackendSender::session(&tx.raw(), &new_id, "main");
                            let _ = tx.send(BackendMsg::Status("已分叉".into()));
                        } else {
                            let _ = tx.send(BackendMsg::Failed(
                                "分叉响应缺少新会话 id，未切换当前会话".into(),
                            ));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "分叉失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ProfileTitle(id, title, slash_receipt) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "title": title.clone() })),
                ) {
                    Ok(_) => {
                        if slash_receipt {
                            let _ = tx.send(BackendMsg::Status(t(initial_locale(), "commands.title.updated").replace("{title}", &title)));
                        }
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "重命名失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::Approve(iid, approved) => {
                submit_owned_interaction(&http, &tx, iid, json!({
                    "kind": "approval",
                    "decision": if approved { "approved" } else { "rejected" }
                }), "审批提交失败（服务端未收到裁决）");
            }
            UiCmd::ApproveFeedback(iid, feedback) => {
                let mut body = json!({ "kind": "approval", "decision": "rejected" });
                if !feedback.trim().is_empty() { body["feedback"] = json!(feedback); }
                submit_owned_interaction(&http, &tx, iid, body, "反馈提交失败（服务端未收到）");
            }
            UiCmd::CancelSession(id) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}:cancel"),
                    Some(json!({ "include_background": false })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("正在停止…".into()));
                        spawn_poll_until_settled(&http, &id, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "停止失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetPermMode(id, mode) => {
                let settled_mode = mode.clone();
                let settled_id = id.clone();
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "permission_mode": mode } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::PermModeSettled(settled_id, settled_mode, true));
                        let _ = tx.send(BackendMsg::Status("权限模式已更新".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::PermModeSettled(settled_id, settled_mode, false));
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "权限切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::SetModel(id, model) => {
                match http.request(
                    "POST",
                    &format!("/api/v1/sessions/{id}/profile"),
                    Some(json!({ "agent_config": { "model": model } })),
                ) {
                    Ok(_) => {
                        let _ = tx.send(BackendMsg::Status("模型已更新".into()));
                        send_sessions(&http, &tx);
                    }
                    Err(e) => {
                        let _ = tx.send(BackendMsg::Failed(tr_fmt_named(initial_locale(), "模型切换失败: {e}", &[("e", (e).to_string())])));
                    }
                }
            }
            UiCmd::ApproveSession(iid) => {
                submit_owned_interaction(&http, &tx, iid, json!({ "kind": "approval", "decision": "approved", "scope": "session" }), "会话级审批提交失败（服务端未收到裁决）");
            }
            UiCmd::ApproveExt(iid, approved, feedback, label) => {
                let mut body = json!({ "kind": "approval", "decision": if approved { "approved" } else { "rejected" } });
                if let Some(feedback) = feedback.map(|feedback| feedback.trim().to_string()).filter(|feedback| !feedback.is_empty()) {
                    body["feedback"] = json!(feedback);
                }
                if let Some(label) = label.filter(|label| !label.is_empty()) { body["selected_label"] = json!(label); }
                submit_owned_interaction(&http, &tx, iid, body, "审批提交失败（服务端未收到裁决）");
            }
            UiCmd::QuestionAnswer(iid, answers, method) => {
                submit_owned_interaction(&http, &tx, iid, json!({ "kind": "question", "answers": answers, "method": method }), "问答提交失败（服务端未收到答案）");
            }
            UiCmd::QuestionDismiss(iid) => {
                submit_owned_interaction(&http, &tx, iid, json!({ "kind": "question", "dismissed": true }), "问答放弃失败（服务端未收到）");
            }
            UiCmd::TaskStop(session_id, agent_id, task_id) => {
                spawn_task_command(
                    http.clone(),
                    tx.raw(),
                    session_id,
                    agent_id,
                    task_id,
                    "task.stop",
                );
            }
            UiCmd::TaskBackground(session_id, agent_id, task_id) => {
                spawn_task_command(
                    http.clone(),
                    tx.raw(),
                    session_id,
                    agent_id,
                    task_id,
                    "task.background",
                );
            }
            UiCmd::TaskWatch(session_id, agent_id, task_id) => {
                let key = (session_id.clone(), agent_id.clone(), task_id.clone());
                if !task_watches.contains_key(&key) {
                    let flag = Arc::new(AtomicBool::new(false));
                    task_watches.insert(key, flag.clone());
                    spawn_task_watch(
                        http.clone(),
                        tx.raw(),
                        session_id,
                        agent_id,
                        task_id,
                        flag,
                    );
                }
            }
            UiCmd::TaskUnwatch(session_id, agent_id, task_id) => {
                let key = (session_id, agent_id, task_id);
                if let Some(flag) = task_watches.remove(&key) {
                    flag.store(true, Ordering::SeqCst);
                }
            }
            UiCmd::UpdateCheckManual => {
                let tx_check = tx.raw();
                std::thread::spawn(move || update_check_worker(tx_check, true));
            }
            UiCmd::UpdateDownload => {
                update_start_download(tx.raw());
            }
            UiCmd::UpdateSetAutoDownload(enabled) => {
                update_write_ui_state_key("updateAutoDownload", Value::Bool(enabled));
            }
        }
    }
    control.shutdown_deadline();
    control.stopping.store(true, Ordering::SeqCst);
    control.requests.cancel();
    control.begin_owned_shutdown();
    prompt_optimizer.cancel();
    ws_generation.fetch_add(1, Ordering::SeqCst);
    super_generation.fetch_add(1, Ordering::SeqCst);
    for generation in side_generations.values() { generation.fetch_add(1, Ordering::SeqCst); }
    for cancel in task_watches.values() { cancel.store(true, Ordering::SeqCst); }
    drop(prompt_optimizer);
    drop(_control_ws);
    control.finish_owned_shutdown();
}

pub fn resolve_desktop_backend_executable() -> Result<BackendExecutable, String> {
    let runtime = crate::apps::desktop::src::main::release::pr_preview_runtime::is_pr_preview_active();
    let preview = crate::apps::desktop::src::main::release::pr_preview_runtime::resolve_pr_preview_backend_executable();
    if runtime {
        return resolve_backend_executable_with(true, preview.as_deref(), !cfg!(debug_assertions), cfg!(windows), "", "", None, Path::exists);
    }
    if let Some(command) = std::env::var("KIMI_DESKTOP_BACKEND_EXE").ok().filter(|value| !value.trim().is_empty()) {
        let path = std::fs::canonicalize(&command).map_err(|error| format!("backend override {command}: {error}"))?;
        if !path.is_file() { return Err(format!("backend override is not a file: {}", path.display())); }
        return Ok(BackendExecutable { command: path.to_string_lossy().to_string(), args: Vec::new(), cwd: path.parent().unwrap_or(Path::new(".")).to_string_lossy().to_string() });
    }
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let directory = executable.parent().ok_or("desktop executable directory is missing")?;
    let resources = if cfg!(target_os = "macos") && directory.join("../Resources").is_dir() { directory.join("../Resources") } else { directory.to_path_buf() };
    let current = std::env::current_dir().map_err(|error| error.to_string())?;
    let app = executable.ancestors().chain(current.ancestors()).find_map(|ancestor| {
        [ancestor.to_path_buf(), ancestor.join("apps/desktop")].into_iter().find(|candidate| candidate.join("src/backend/entry.ts").is_file())
    }).unwrap_or(current);
    let bun = std::env::var("KIMI_BUN_BINARY").ok();
    resolve_backend_executable_with(false, None, !cfg!(debug_assertions), cfg!(windows), &resources.to_string_lossy(), &app.to_string_lossy(), bun.as_deref(), Path::exists)
}

fn wait_backend_exit(child: &mut Child, timeout: Duration) -> Result<bool, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if child.try_wait().map_err(|error| format!("backend wait: {error}"))?.is_some() {
            child.wait().map_err(|error| format!("backend reap: {error}"))?;
            return Ok(true);
        }
        if std::time::Instant::now() >= deadline { return Ok(false); }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn run_owned_picker(mut command: Command, control: &BackendRunControl) -> Result<std::process::Output, String> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().map_err(|error| format!("file picker spawn: {error}"))?;
    let stdout = child.stdout.take().ok_or("file picker stdout missing")?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Err(error) => break Err(format!("file picker wait: {error}")),
            Ok(None) => {}
        }
        if control.stopping.load(Ordering::SeqCst) {
            break Err("file picker cancelled during shutdown".to_string());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let status = match status {
        Ok(status) => status,
        Err(error) => {
            let deadline = if control.stopping.load(Ordering::SeqCst) { control.shutdown_deadline() }
                else { std::time::Instant::now() + Duration::from_millis(EXIT_TIMEOUT_MS + TASKKILL_TIMEOUT_MS) };
            if !kill_process_tree_until(child.id(), deadline.min(std::time::Instant::now() + Duration::from_millis(TASKKILL_TIMEOUT_MS))) { let _ = child.kill(); }
            let cleanup = wait_backend_exit(&mut child, deadline.saturating_duration_since(std::time::Instant::now()));
            control.track_reader(reader);
            if !matches!(cleanup, Ok(true)) {
                let failure = match cleanup { Err(failure) => failure, _ => "file picker did not exit during shutdown".into() };
                *control.failure.lock().unwrap_or_else(|error| error.into_inner()) = Some(failure.clone());
                return Err(format!("{error}; {failure}"));
            }
            return Err(error);
        }
    };
    let stdout = rx.recv_timeout(Duration::from_millis(EXIT_TIMEOUT_MS)).map_err(|error| error.to_string()).and_then(|bytes| bytes.map_err(|error| error.to_string()));
    if reader.is_finished() { let _ = reader.join(); }
    else { control.track_reader(reader); }
    let stdout = stdout?;
    if stdout.len() > 4 * 1024 * 1024 { return Err("file picker output exceeds 4 MiB".into()); }
    child.wait().map_err(|error| error.to_string())?;
    Ok(std::process::Output { status, stdout, stderr: Vec::new() })
}

pub fn stop_backend_child(child: &mut Child) -> Result<(), String> {
    stop_backend_child_until(child, std::time::Instant::now() + Duration::from_millis(ENGINE_STOP_TIMEOUT_MS + EXIT_TIMEOUT_MS + TASKKILL_TIMEOUT_MS))
}

fn stop_backend_child_until(child: &mut Child, deadline: std::time::Instant) -> Result<(), String> {
    if wait_backend_exit(child, Duration::ZERO)? { return Ok(()); }
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(ENGINE_STOP_COMMAND.as_bytes()).and_then(|_| stdin.flush());
    }
    let grace = Duration::from_millis(ENGINE_STOP_TIMEOUT_MS).min(deadline.saturating_duration_since(std::time::Instant::now()));
    if wait_backend_exit(child, grace)? { return Ok(()); }
    let cleanup_deadline = deadline.min(std::time::Instant::now() + Duration::from_millis(TASKKILL_TIMEOUT_MS));
    if !kill_process_tree_until(child.id(), cleanup_deadline) {
        if wait_backend_exit(child, Duration::ZERO)? { return Ok(()); }
        child.kill().map_err(|error| format!("backend force-stop: {error}"))?;
    }
    if wait_backend_exit(child, deadline.saturating_duration_since(std::time::Instant::now()))? { Ok(()) } else { Err("backend did not exit after process-tree cleanup".into()) }
}

pub fn spawn_backend() -> Result<(Http, Child), String> {
    spawn_backend_controlled(None)
}

fn backend_launch_command(executable: &BackendExecutable) -> Command {
    let mut command = Command::new(&executable.command);
    command.args(&executable.args).current_dir(&executable.cwd);
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    if let Some(assets) = backend_web_assets_dir(Path::new(&executable.cwd)) {
        command.env("KIMI_DESKTOP_WEB_ASSETS", assets);
    }
    command
}

fn spawn_backend_controlled(control: Option<&BackendRunControl>) -> Result<(Http, Child), String> {
    let executable = resolve_desktop_backend_executable()?;
    let token = desktop_server_secret();
    let mut cmd = backend_launch_command(&executable);
    cmd.env("KIMI_DESKTOP_TOKEN", &token);
    cmd.env("KIMI_DESKTOP_VERSION", crate::app::identity::native_desktop_version());
    cmd.env(
        "KIMI_DESKTOP_DEBUG_ENDPOINTS",
        if cfg!(debug_assertions) { "1" } else { "0" },
    );
    if let Some((bridge_url, bridge_token)) = BRIDGE_URL_TOKEN.get() {
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_URL", bridge_url);
        cmd.env("KIMI_DESKTOP_BROWSER_HOST_TOKEN", bridge_token);
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped());
    let log_path = kimi_home().join("desktop-backend-stderr.log");
    rotate_backend_stderr_log(&log_path);
    match std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        Ok(f) => {
            cmd.stderr(f);
        }
        Err(_) => {
            cmd.stderr(Stdio::null());
        }
    }
#[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("spawn backend: {e}"))?;
    match spawn_backend_finish_controlled(&mut child, token, control) {
        Ok(http) => Ok((http, child)),
        Err(error) => match stop_backend_child_until(&mut child, control.map(BackendRunControl::shutdown_deadline).unwrap_or_else(|| std::time::Instant::now() + Duration::from_millis(ENGINE_STOP_TIMEOUT_MS + EXIT_TIMEOUT_MS + TASKKILL_TIMEOUT_MS))) {
            Ok(()) => Err(error),
            Err(cleanup) => Err(format!("{error}; {cleanup}")),
        },
    }
}

pub fn spawn_backend_finish(child: &mut Child, token: String) -> Result<Http, String> {
    spawn_backend_finish_controlled(child, token, None)
}

fn spawn_backend_finish_controlled(child: &mut Child, token: String, control: Option<&BackendRunControl>) -> Result<Http, String> {
    let stdout = child.stdout.take().ok_or("backend stdout missing")?;
    let (line_tx, line_rx) = std::sync::mpsc::sync_channel::<Result<String, String>>(16);
    let reader_task = std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut oversized = false;
        loop {
            line.clear();
            match std::io::Read::by_ref(&mut reader).take(64 * 1024 + 1).read_until(b'\n', &mut line) {
                Ok(0) => {
                    let _ = line_tx.send(Err("backend exited before ready".to_string()));
                    break;
                }
                Ok(_) => {
                    let complete = line.last() == Some(&b'\n');
                    if !oversized && line.len() <= 64 * 1024 {
                        let _ = line_tx.send(Ok(String::from_utf8_lossy(&line).into_owned()));
                    }
                    oversized = !complete;
                }
                Err(e) => {
                    let _ = line_tx.send(Err(format!("read ready line: {e}")));
                    break;
                }
            }
        }
    });
    if let Some(control) = control {
        control.track_reader(reader_task);
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let origin = loop {
        if control.is_some_and(|control| control.stopping.load(Ordering::SeqCst)) { return Err("backend startup cancelled".into()); }
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err("backend did not report ready within 60000ms".to_string());
        }
        let line = match line_rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
            Ok(line) => line?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(error) => return Err(format!("backend ready channel: {error}")),
        };
        if line.len() > 64 * 1024 {
            continue;
        }
        let Ok(ready) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if ready.get("type").and_then(Value::as_str) != Some("ready") {
            continue;
        }
        let port_ok = ready
            .get("port")
            .and_then(Value::as_i64)
            .map(|p| p > 0)
            .unwrap_or(false);
        if !port_ok {
            continue;
        }
        if let Some(origin) = ready.get("origin").and_then(Value::as_str) {
            break origin.to_string();
        }
    };
    let addr = origin
        .strip_prefix("http://")
        .ok_or("origin not http")?
        .to_string();
    Ok(Http {
        addr,
        token: Arc::new(std::sync::Mutex::new(token)),
        token_from_file: false,
        host_router: hostRouting::HostRouter::default(),
        session_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
        ws_hosts: Arc::new(std::sync::Mutex::new(std::collections::HashMap::new())),
    })
}

pub fn run_command_capped(
    mut cmd: Command,
    timeout: Duration,
    max_stdout: usize,
) -> Result<(bool, String, String), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("spawn: {e}"))?;
    let mut stdout = child.stdout.take().ok_or("stdout missing")?;
    let mut stderr = child.stderr.take().ok_or("stderr missing")?;
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stderr.by_ref().take(64 * 1024 + 1);
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = stdout.by_ref().take((max_stdout as u64).saturating_add(1));
        let _ = limited.read_to_end(&mut buf);
        buf
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return Err(format!("command timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("wait: {e}")),
        }
    };
    let out = out_handle.join().unwrap_or_default();
    let err_out = err_handle.join().unwrap_or_default();
    if out.len() > max_stdout {
        return Err(format!("command output exceeds {max_stdout} bytes"));
    }
    Ok((
        status.success(),
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err_out).into_owned(),
    ))
}

// ---------------------------------------------------------------------------
// Exact port of `apps/desktop/src/main/server/backend-process.ts` (430 lines).
// ---------------------------------------------------------------------------

pub const BACKEND_PROCESS_TS_SOURCE: &str = "apps/desktop/src/main/server/backend-process.ts";
pub const BACKEND_PROCESS_TS_LINES: usize = 430;

pub const READY_TIMEOUT_MS: u64 = 60_000;
pub const EXIT_TIMEOUT_MS: u64 = 5_000;
pub const ENGINE_STOP_TIMEOUT_MS: u64 = 2_000;
pub const TASKKILL_TIMEOUT_MS: u64 = 5_000;
pub const ENGINE_STOP_COMMAND: &str = "{\"type\":\"engine.stop\"}\n";
pub const HOSTS_RECOVER_COMMAND: &str = "{\"type\":\"hosts.recover\"}\n";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendTelemetryTarget {
    pub url: String,
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserTestEndpointTarget {
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyMessage {
    pub origin: String,
    pub port: u16,
    pub telemetry: Option<BackendTelemetryTarget>,
    pub browser_test_endpoint: Option<BrowserTestEndpointTarget>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyResolveMessage {
    pub id: i64,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendExecutable {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackendTelemetryEnv {
    pub device_id: String,
    pub theme: String,
    pub launch_id: String,
    pub release_channel: String,
    pub locale: Option<String>,
    pub first_launch: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopBackendProcessEnvOptions {
    pub token: String,
    pub version: String,
    pub web_assets_dir: Option<String>,
    pub extra_cors_origins: Vec<String>,
    pub debug_endpoints: bool,
    pub browser_host_url: Option<String>,
    pub browser_host_token: Option<String>,
    pub has_feedback_proxy: bool,
    pub telemetry: Option<BackendTelemetryEnv>,
}

pub fn parse_proxy_resolve_message(line: &str) -> Option<ProxyResolveMessage> {
    let value: Value = serde_json::from_str(line).ok()?;
    let fields = value.as_object()?;
    if fields.get("type").and_then(Value::as_str) != Some("proxy.resolve") {
        return None;
    }
    let id_val = fields.get("id")?.as_f64()?;
    if !id_val.is_finite() || id_val.fract() != 0.0 || id_val <= 0.0 || id_val > (i64::MAX as f64) {
        return None;
    }
    let url = fields.get("url")?.as_str()?;
    if url.is_empty() {
        return None;
    }
    Some(ProxyResolveMessage {
        id: id_val as i64,
        url: url.to_string(),
    })
}

pub fn proxy_resolution_error(name: Option<&str>, message: &str, code: Option<&str>) -> Value {
    let mut obj = serde_json::Map::new();
    if let Some(n) = name {
        obj.insert("name".into(), Value::String(n.to_string()));
    }
    obj.insert("message".into(), Value::String(message.to_string()));
    if let Some(c) = code {
        obj.insert("code".into(), Value::String(c.to_string()));
    }
    Value::Object(obj)
}

pub fn build_proxy_resolve_result(id: i64, pac_or_error: Result<&str, Value>) -> Value {
    match pac_or_error {
        Ok(pac) => json!({ "type": "proxy.resolve.result", "id": id, "pac": pac }),
        Err(error) => json!({ "type": "proxy.resolve.result", "id": id, "error": error }),
    }
}

pub fn parse_backend_ready(line: &str) -> Option<ReadyMessage> {
    let value: Value = serde_json::from_str(line).ok()?;
    let fields = value.as_object()?;
    if fields.get("type").and_then(Value::as_str) != Some("ready") {
        return None;
    }
    let origin = fields.get("origin")?.as_str()?.to_string();
    let port_f64 = fields.get("port")?.as_f64()?;
    if !port_f64.is_finite() || port_f64.fract() != 0.0 || port_f64 <= 0.0 || port_f64 > (u16::MAX as f64) {
        return None;
    }
    let browser_test_endpoint = fields
        .get("browserTestEndpoint")
        .and_then(Value::as_object)
        .and_then(|obj| obj.get("url").and_then(Value::as_str))
        .map(|url| BrowserTestEndpointTarget {
            url: url.to_string(),
        });
    let telemetry = fields
        .get("telemetry")
        .and_then(Value::as_object)
        .and_then(|obj| {
            let url = obj.get("url").and_then(Value::as_str)?;
            let token = obj.get("token").and_then(Value::as_str)?;
            Some(BackendTelemetryTarget {
                url: url.to_string(),
                token: token.to_string(),
            })
        });
    Some(ReadyMessage {
        origin,
        port: port_f64 as u16,
        telemetry,
        browser_test_endpoint,
    })
}

pub fn resolve_backend_executable_with<F>(
    pr_preview_active: bool,
    pr_preview_executable: Option<&str>,
    is_packaged: bool,
    is_windows: bool,
    resources_path: &str,
    app_path: &str,
    bun_binary_override: Option<&str>,
    exists: F,
) -> Result<BackendExecutable, String>
where
    F: Fn(&Path) -> bool,
{
    if pr_preview_active {
        let Some(command) = pr_preview_executable else {
            return Err("PR preview backend executable is missing; refusing to fall back to the host backend".into());
        };
        let cwd = Path::new(command)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        return Ok(BackendExecutable {
            command: command.to_string(),
            args: Vec::new(),
            cwd,
        });
    }
    if is_packaged {
        let name = if is_windows {
            "kimi-desktop-backend.exe"
        } else {
            "kimi-desktop-backend"
        };
        let command = Path::new(resources_path).join("backend").join(name);
        if !exists(&command) {
            return Err(format!("Bun backend executable missing at {}", command.display()));
        }
        return Ok(BackendExecutable {
            command: command.to_string_lossy().to_string(),
            args: Vec::new(),
            cwd: resources_path.to_string(),
        });
    }
    let entry = Path::new(app_path).join("src").join("backend").join("entry.ts");
    if !exists(&entry) {
        return Err(format!("Bun backend entry missing at {}", entry.display()));
    }
    Ok(BackendExecutable {
        command: bun_binary_override.unwrap_or("bun").to_string(),
        args: vec![entry.to_string_lossy().to_string()],
        cwd: app_path.to_string(),
    })
}

pub fn build_backend_process_env(options: &DesktopBackendProcessEnvOptions) -> Vec<(String, String)> {
    let mut env = vec![
        ("KIMI_DESKTOP_TOKEN".to_string(), options.token.clone()),
        ("KIMI_DESKTOP_VERSION".to_string(), options.version.clone()),
        (
            "KIMI_DESKTOP_DEBUG_ENDPOINTS".to_string(),
            if options.debug_endpoints { "1" } else { "0" }.to_string(),
        ),
    ];
    if let Some(dir) = &options.web_assets_dir {
        env.push(("KIMI_DESKTOP_WEB_ASSETS".to_string(), dir.clone()));
    }
    if !options.extra_cors_origins.is_empty() {
        env.push((
            "KIMI_DESKTOP_CORS_ORIGINS".to_string(),
            options.extra_cors_origins.join(","),
        ));
    }
    if let (Some(url), Some(token)) = (&options.browser_host_url, &options.browser_host_token) {
        env.push(("KIMI_DESKTOP_BROWSER_HOST_URL".to_string(), url.clone()));
        env.push(("KIMI_DESKTOP_BROWSER_HOST_TOKEN".to_string(), token.clone()));
    }
    if options.has_feedback_proxy {
        env.push(("KIMI_DESKTOP_FEEDBACK_PROXY".to_string(), "1".to_string()));
    }
    if let Some(t) = &options.telemetry {
        env.push(("KIMI_DESKTOP_DEVICE_ID".to_string(), t.device_id.clone()));
        env.push(("KIMI_DESKTOP_THEME".to_string(), t.theme.clone()));
        env.push(("KIMI_DESKTOP_LAUNCH_ID".to_string(), t.launch_id.clone()));
        env.push(("KIMI_DESKTOP_RELEASE_CHANNEL".to_string(), t.release_channel.clone()));
        if let Some(locale) = &t.locale {
            env.push(("KIMI_DESKTOP_LOCALE".to_string(), locale.clone()));
        }
        env.push((
            "KIMI_DESKTOP_FIRST_LAUNCH".to_string(),
            if t.first_launch { "1" } else { "0" }.to_string(),
        ));
    }
    env
}

pub fn kill_process_tree_sync_windows(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(test)]
mod backend_process_ts_tests {
    use super::*;

    #[core::prelude::v1::test]
    fn parses_ready_and_proxy_resolve_messages() {
        let ready = parse_backend_ready(
            r#"{"type":"ready","origin":"http://127.0.0.1:4321","port":4321,"telemetry":{"url":"http://127.0.0.1:9999","token":"tok"},"browserTestEndpoint":{"url":"http://127.0.0.1:8888"}}"#,
        )
        .unwrap();
        assert_eq!(ready.origin, "http://127.0.0.1:4321");
        assert_eq!(ready.port, 4321);
        assert_eq!(ready.telemetry.unwrap().token, "tok");
        assert_eq!(ready.browser_test_endpoint.unwrap().url, "http://127.0.0.1:8888");
        assert!(parse_backend_ready(r#"{"type":"ready","origin":"x","port":0}"#).is_none());
        assert!(parse_backend_ready(r#"{"type":"ready","origin":"x","port":1.5}"#).is_none());
        assert!(parse_backend_ready("not json").is_none());

        let proxy = parse_proxy_resolve_message(r#"{"type":"proxy.resolve","id":7,"url":"https://a.com"}"#).unwrap();
        assert_eq!(proxy.id, 7);
        assert_eq!(proxy.url, "https://a.com");
        assert!(parse_proxy_resolve_message(r#"{"type":"proxy.resolve","id":0,"url":"https://a.com"}"#).is_none());
        assert!(parse_proxy_resolve_message(r#"{"type":"proxy.resolve","id":1,"url":""}"#).is_none());

        let ok = build_proxy_resolve_result(7, Ok("DIRECT"));
        assert_eq!(ok["pac"], "DIRECT");
        let err = build_proxy_resolve_result(7, Err(proxy_resolution_error(Some("Error"), "boom", Some("EFAIL"))));
        assert_eq!(err["error"]["code"], "EFAIL");
    }

    #[core::prelude::v1::test]
    fn resolves_backend_executable_and_env() {
        let preview = resolve_backend_executable_with(
            true,
            Some("C:\\preview\\kimi-desktop-backend.exe"),
            false,
            true,
            "C:\\res",
            "C:\\app",
            None,
            |_| true,
        )
        .unwrap();
        assert_eq!(preview.command, "C:\\preview\\kimi-desktop-backend.exe");
        assert!(preview.args.is_empty());
        assert!(resolve_backend_executable_with(true, None, true, true, "C:\\res", "C:\\app", None, |_| true).is_err());

        let packaged = resolve_backend_executable_with(false, None, true, true, "C:\\res", "C:\\app", None, |_| true).unwrap();
        assert!(packaged.command.ends_with("kimi-desktop-backend.exe"));
        assert!(resolve_backend_executable_with(false, None, true, true, "C:\\res", "C:\\app", None, |_| false).is_err());

        let dev = resolve_backend_executable_with(false, None, false, false, "/res", "/app", Some("/usr/bin/bun"), |_| true).unwrap();
        assert_eq!(dev.command, "/usr/bin/bun");
        assert_eq!(dev.args.len(), 1);
        assert!(dev.args[0].ends_with("entry.ts"));

        let env = build_backend_process_env(&DesktopBackendProcessEnvOptions {
            token: "sec".into(),
            version: "2.11.0".into(),
            debug_endpoints: true,
            extra_cors_origins: vec!["http://localhost:3000".into()],
            has_feedback_proxy: true,
            telemetry: Some(BackendTelemetryEnv {
                device_id: "d1".into(),
                theme: "dark".into(),
                launch_id: "l1".into(),
                release_channel: "dev".into(),
                locale: Some("zh".into()),
                first_launch: true,
            }),
            ..Default::default()
        });
        assert!(env.iter().any(|(k, v)| k == "KIMI_DESKTOP_TOKEN" && v == "sec"));
        assert!(env.iter().any(|(k, v)| k == "KIMI_DESKTOP_DEBUG_ENDPOINTS" && v == "1"));
        assert!(env.iter().any(|(k, v)| k == "KIMI_DESKTOP_FEEDBACK_PROXY" && v == "1"));
        assert!(env.iter().any(|(k, v)| k == "KIMI_DESKTOP_FIRST_LAUNCH" && v == "1"));
        assert!(env.iter().any(|(k, v)| k == "KIMI_DESKTOP_LOCALE" && v == "zh"));
    }
}

#[cfg(test)]
mod prompt_optimizer_tests {
    use super::*;
    use crate::packages::app_components::src::composer::prompt_optimize_dialog::PromptOptimizeState;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};

    const WAIT: Duration = Duration::from_secs(5);

    fn loopback() -> (TcpListener, Http) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let http = Http {
            addr: listener.local_addr().unwrap().to_string(),
            token: Arc::new(std::sync::Mutex::new("test-token".to_string())),
            token_from_file: false,
            host_router: hostRouting::HostRouter::default(),
            session_hosts: Default::default(),
            ws_hosts: Default::default(),
        };
        (listener, http)
    }

    fn request(listener: &TcpListener) -> (TcpStream, String, Value) {
        let (stream, headers, body) = raw_request(listener);
        let body = if body.is_empty() { Value::Null } else { serde_json::from_slice(&body).unwrap() };
        (stream, headers, body)
    }

    fn raw_request(listener: &TcpListener) -> (TcpStream, String, Vec<u8>) {
        let start = std::time::Instant::now();
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(start.elapsed() < WAIT, "request did not reach the loopback server");
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("accept: {error}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut headers = String::new();
        let mut length = 0;
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line == "\r\n" { break; }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse::<usize>().unwrap();
            }
            headers.push_str(&line);
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        drop(reader);
        if headers.starts_with("GET /api/v1/ws HTTP/1.1\r\n") {
            stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n\x88\x02\x03\xf0").unwrap();
            return raw_request(listener);
        }
        if headers.starts_with("GET /api/v1/hosts HTTP/1.1\r\n") {
            respond(stream, json!({ "code": 0, "data": { "items": [
                { "id": "host", "status": "ready" },
                { "id": "host/1", "status": "ready" },
                { "id": "host/2", "status": "ready" }
            ] } }));
            return raw_request(listener);
        }
        (stream, headers, body)
    }

    fn respond(mut stream: TcpStream, envelope: Value) {
        let body = envelope.to_string();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    }

    fn config(listener: &TcpListener) {
        let (stream, headers, _) = request(listener);
        assert!(headers.starts_with("GET /api/v1/config HTTP/1.1\r\n"));
        respond(stream, json!({ "code": 0, "data": { "prompt_optimizer": { "timeout_ms": 9000, "effort": "high" } } }));
    }

    fn assert_closed(stream: &mut TcpStream) {
        let mut byte = [0];
        match stream.read(&mut byte) {
            Ok(0) => {}
            Err(error) if matches!(error.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted) => {}
            other => panic!("cancel did not shut down the connection: {other:?}"),
        }
    }

    fn wait<T>(worker: &mut PromptOptimizeWorker, http: &Http, tx: &Sender<BackendMsg>, rx: &Receiver<T>) -> T {
        let started = std::time::Instant::now();
        loop {
            worker.reap(http, tx);
            match rx.recv_timeout(Duration::from_millis(1)) {
                Ok(value) => return value,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    assert!(started.elapsed() < WAIT, "optimizer did not complete");
                }
                Err(error) => panic!("optimizer disconnected: {error}"),
            }
        }
    }

    fn apply(state: &mut PromptOptimizeState, message: BackendMsg) -> (u64, String) {
        match message {
            BackendMsg::OptimizedPrompt(seq, session_id, text) => {
                assert!(state.receive(Some(&session_id), seq, &session_id, Ok(text)));
                (seq, session_id)
            }
            BackendMsg::OptimizeFailed(seq, session_id, error) => {
                assert!(state.receive(Some(&session_id), seq, &session_id, Err(error.clone())));
                (seq, error)
            }
            _ => panic!("unexpected backend message"),
        }
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_production_dispatcher_handles_commands_and_cancellation_while_running() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with("GET /api/v1/sessions?"));
                respond(stream, json!({ "code": 0, "data": { "items": [] } }));
            }
            for endpoint in ["meta", "models"] {
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with(&format!("GET /api/v1/{endpoint} HTTP/1.1\r\n")));
                respond(stream, json!({ "code": 0, "data": { "items": [] } }));
            }
            config(&listener);
            let (mut optimize, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/sessions/s1:optimize HTTP/1.1\r\n"));
            assert_eq!(body["timeout_ms"], 9000);
            started_tx.send(()).unwrap();
            let (probe, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/config HTTP/1.1\r\n"));
            respond(probe, json!({ "code": 0, "data": { "dispatcher_live": true } }));
            assert_closed(&mut optimize);
        });
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        let mut state = PromptOptimizeState::default();
        cmd_tx.send(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None)).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        cmd_tx.send(UiCmd::ConfigModelsFetch).unwrap();
        loop {
            match rx.recv_timeout(WAIT).unwrap() {
                BackendMsg::ConfigModels(data) => {
                    assert_eq!(data["dispatcher_live"], true);
                    break;
                }
                BackendMsg::OptimizedPrompt(..) | BackendMsg::OptimizeFailed(..) => panic!("optimizer ended before cancellation"),
                _ => {}
            }
        }
        cmd_tx.send(state.invalidate().unwrap()).unwrap();
        server.join().unwrap();
        drop(cmd_tx);
        dispatcher.join().unwrap();
        assert!(rx.try_iter().all(|message| !matches!(message, BackendMsg::OptimizedPrompt(..) | BackendMsg::OptimizeFailed(..))));
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_retains_only_latest_pending_retry_without_blocking_dispatch() {
        let (listener, http) = loopback();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || release_rx.recv_timeout(WAIT).unwrap());
        let mut worker = PromptOptimizeWorker {
            active: Some(PromptOptimizeJob {
                session_id: "previous".into(),
                seq: 0,
                cancellation: Default::default(),
                thread: Some(thread),
            }),
            pending: None,
            last_seq: 0,
        };
        let server = std::thread::spawn(move || {
            config(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["text"], "latest");
            respond(stream, json!({ "code": 0, "data": { "prompt": "latest result" } }));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut state = PromptOptimizeState::default();
        let first = state.start("s1".into(), "first".into(), "first".into(), vec![], None);
        let UiCmd::OptimizePrompt { cancellation: first_cancel, .. } = &first else { panic!("expected optimization"); };
        let first_cancel = first_cancel.clone();
        worker.handle_command(first, &http, &tx);
        worker.handle_command(state.start("s1".into(), "latest".into(), "latest".into(), vec![], None), &http, &tx);
        assert!(first_cancel.is_cancelled());
        assert!(worker.active.as_ref().unwrap().cancellation.is_cancelled());
        assert!(matches!(worker.pending.as_ref(), Some(UiCmd::OptimizePrompt { text, .. }) if text == "latest"));
        release_tx.send(()).unwrap();
        apply(&mut state, wait(&mut worker, &http, &tx, &rx));
        assert_eq!(state.accept(Some("s1"), "latest", None, false).as_deref(), Some("latest result"));
        drop(worker);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_keeps_dispatcher_live_and_uses_saved_config_routing_and_auth() {
        let (listener, http) = loopback();
        http.host_router.setSessionHost("s/1", "remote/1");
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            config(&listener);
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/remote%2F1/proxy/api/v1/sessions/s%2F1:optimize HTTP/1.1\r\n"));
            assert!(headers.contains("Authorization: Bearer test-token\r\n"));
            assert!(headers.contains("X-Kimi-Client-Name: kimi-code-desktop\r\n"));
            assert_eq!(body, json!({ "text": "draft", "recent_turns": ["before"], "timeout_ms": 9000, "thinking": "high" }));
            started_tx.send(()).unwrap();
            let (probe, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /probe HTTP/1.1\r\n"));
            respond(probe, json!({ "code": 0, "data": { "alive": true } }));
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "code": 0, "data": { "prompt": "  optimized  " } }));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        worker.handle_command(state.start("s/1".into(), "draft".into(), "draft".into(), vec!["before".into()], None), &http, &tx);
        wait(&mut worker, &http, &tx, &started_rx);
        assert_eq!(http.request_timeout("GET", "/probe", None, 2).unwrap()["alive"], true);
        release_tx.send(()).unwrap();
        let (_, session_id) = apply(&mut state, wait(&mut worker, &http, &tx, &rx));
        assert_eq!(session_id, "s/1");
        assert_eq!(state.accept(Some("s/1"), "draft", None, false).as_deref(), Some("optimized"));
        drop(worker);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancel_closes_connection_and_rejects_late_success_and_failure() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            config(&listener);
            let (mut stream, _, _) = request(&listener);
            started_tx.send(()).unwrap();
            assert_closed(&mut stream);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n{\"code\":0,\"data\":{\"prompt\":\"late\"}}");
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
        wait(&mut worker, &http, &tx, &started_rx);
        let command = state.invalidate().unwrap();
        let UiCmd::CancelOptimizePrompt(_, seq) = &command else { panic!("expected cancellation"); };
        let seq = *seq;
        worker.handle_command(command, &http, &tx);
        server.join().unwrap();
        assert!(rx.try_recv().is_err());
        assert!(!state.receive(Some("s1"), seq, "s1", Ok("late".into())));
        assert!(!state.receive(Some("s1"), seq, "s1", Err("late error".into())));
        assert!(!state.open);
        assert!(state.accept(Some("s1"), "draft", None, false).is_none());
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_cancel_during_config_prevents_optimize_request() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/config HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            assert_closed(&mut stream);
            assert!(matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
        wait(&mut worker, &http, &tx, &started_rx);
        worker.handle_command(state.invalidate().unwrap(), &http, &tx);
        server.join().unwrap();
        assert!(rx.try_recv().is_err());
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_retry_uses_new_sequence_and_five_minute_timeout() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            config(&listener);
            let (stream, _, _) = request(&listener);
            respond(stream, json!({ "code": 40948, "msg": "deadline exceeded" }));
            config(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["timeout_ms"], 300_000);
            assert_eq!(body["thinking"], "high");
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "code": 0, "data": { "prompt": "retry result" } }));
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
        let (old_seq, _) = apply(&mut state, wait(&mut worker, &http, &tx, &rx));
        assert_eq!(state.phase, "timeout");
        worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], Some(300_000)), &http, &tx);
        wait(&mut worker, &http, &tx, &started_rx);
        worker.handle_command(UiCmd::CancelOptimizePrompt("s1".into(), old_seq), &http, &tx);
        assert!(!state.receive(Some("s1"), old_seq, "s1", Ok("old result".into())));
        assert!(!state.receive(Some("s1"), old_seq, "s1", Err("old failure".into())));
        assert_eq!(state.phase, "running");
        release_tx.send(()).unwrap();
        let (new_seq, _) = apply(&mut state, wait(&mut worker, &http, &tx, &rx));
        assert!(new_seq > old_seq);
        assert_eq!(state.accept(Some("s1"), "draft", None, false).as_deref(), Some("retry result"));
        drop(worker);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_empty_and_invalid_success_payloads_report_failure() {
        let (listener, http) = loopback();
        let invalid = vec![Value::Null, json!({}), json!({ "prompt": null }), json!({ "prompt": 3 }), json!({ "prompt": "" }), json!({ "prompt": " \n\t " })];
        let count = invalid.len();
        let server = std::thread::spawn(move || {
            for data in invalid {
                config(&listener);
                let (stream, _, _) = request(&listener);
                respond(stream, json!({ "code": 0, "data": data }));
            }
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        for _ in 0..count {
            worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
            let message = wait(&mut worker, &http, &tx, &rx);
            assert!(matches!(&message, BackendMsg::OptimizeFailed(_, session_id, error) if session_id == "s1" && error.contains("invalid prompt optimizer response")));
            apply(&mut state, message);
            assert!(!state.open);
        }
        drop(worker);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_session_transitions_and_worker_drop_cancel_connections() {
        let commands = vec![
            Some(UiCmd::OpenSession("s2".into())),
            Some(UiCmd::NewSession(false, false, None)),
            Some(UiCmd::NewSessionIn("workspace".into(), false, false, None)),
            Some(UiCmd::NewSessionWithText("text".into(), vec![], vec![], false, false, None)),
            Some(UiCmd::NewSessionWithSkill("skill".into(), "path".into(), None, false, false, None)),
            Some(UiCmd::DeleteSession("s1".into(), false, false)),
            Some(UiCmd::ArchiveSession("s1".into())),
            Some(UiCmd::ArchiveSessions(vec!["s1".into()])),
            None,
        ];
        for (command_index, command) in commands.into_iter().enumerate() {
            let (listener, http) = loopback();
            let (started_tx, started_rx) = std::sync::mpsc::sync_channel(0);
            let server = std::thread::spawn(move || {
                config(&listener);
                let (mut stream, _, _) = request(&listener);
                started_tx.send(()).unwrap();
                assert_closed(&mut stream);
            });
            let (tx, rx) = std::sync::mpsc::channel();
            let mut worker = PromptOptimizeWorker::default();
            let mut state = PromptOptimizeState::default();
            worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
            wait(&mut worker, &http, &tx, &started_rx);
            if let Some(command) = command {
                worker.invalidate_for_command(&command);
                assert!(state.invalid_for_session(Some("s1")), "command {command_index} did not cancel the owned optimizer");
            } else {
                drop(worker);
                server.join().unwrap();
                assert!(state.invalid_for_session(Some("s1")));
                assert!(rx.try_recv().is_err());
                continue;
            }
            server.join().unwrap_or_else(|error| panic!("optimizer connection remained open for command {command_index}: {error:?}"));
            drop(worker);
            assert!(rx.try_recv().is_err());
        }
    }

    #[core::prelude::v1::test]
    fn prompt_optimizer_ui_drop_shuts_down_live_connection() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            config(&listener);
            let (mut stream, _, _) = request(&listener);
            started_tx.send(()).unwrap();
            assert_closed(&mut stream);
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = PromptOptimizeWorker::default();
        let mut state = PromptOptimizeState::default();
        worker.handle_command(state.start("s1".into(), "draft".into(), "draft".into(), vec![], None), &http, &tx);
        wait(&mut worker, &http, &tx, &started_rx);
        drop(state);
        server.join().unwrap();
        drop(worker);
        assert!(rx.try_recv().is_err());
    }

    #[core::prelude::v1::test]
    fn production_context_dispatcher_owns_data_details_and_errors_and_rejects_superseded_requests() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = channel();
        let (release_tx, release_rx) = channel();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/context-dispatch/context/items?agent_id=main&offset=0&limit=1 HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "code": 0, "data": { "summary": { "version": "old" }, "items": [{ "id": "old-row" }] } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/context-dispatch/context/items?agent_id=main&role=user&offset=0&limit=1 HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "summary": { "version": "new" }, "items": [{ "id": "new-row", "role": "user" }], "total": 1, "has_more": false } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/context-dispatch/context/items/old%2Fitem?agent_id=main HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "code": 40401, "msg": "superseded item unavailable" }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/context-dispatch/context/items/new%2Fitem?agent_id=main HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "id": "new/item", "content": "current detail" } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/context-other/context/items?agent_id=worker&offset=0&limit=1 HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 40401, "msg": "other context unavailable" }));
        });
        let (cmd_tx, cmd_rx) = channel();
        let (tx, rx) = channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        cmd_tx.send(UiCmd::RefreshContext("context-dispatch".into(), "main".into(), vec![], 0, 1, false)).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        cmd_tx.send(UiCmd::RefreshContext("context-dispatch".into(), "main".into(), vec!["user".into()], 0, 1, false)).unwrap();
        release_tx.send(()).unwrap();
        let mut store = SessionEventStore::default();
        let mut rejected_data = false;
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(owner.session_id, "context-dispatch");
                assert_eq!(owner.agent_id, "main");
                let BackendMsg::ContextData(summary, _, rows, total, has_more, append) = message.as_ref() else { panic!("unexpected context message"); };
                let accepted = store.accept(&owner, &message, Some("context-dispatch"), "main");
                if summary["version"] == "old" {
                    assert!(!accepted);
                    rejected_data = true;
                } else {
                    assert!(accepted);
                    assert!(rejected_data);
                    assert_eq!(rows[0].id, "new-row");
                    assert_eq!(*total, 1);
                    assert!(!*has_more && !*append);
                    break;
                }
            }
        }
        cmd_tx.send(UiCmd::FetchContextItem("context-dispatch".into(), "main".into(), "old/item".into())).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        cmd_tx.send(UiCmd::FetchContextItem("context-dispatch".into(), "main".into(), "new/item".into())).unwrap();
        release_tx.send(()).unwrap();
        let mut rejected_detail_error = false;
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(owner.session_id, "context-dispatch");
                assert_eq!(owner.agent_id, "main");
                match message.as_ref() {
                    BackendMsg::Status(error) => {
                        assert!(error.contains("superseded item unavailable"));
                        assert!(!store.accept(&owner, &message, Some("context-dispatch"), "main"));
                        rejected_detail_error = true;
                    }
                    BackendMsg::ContextItemDetail(detail) => {
                        assert!(rejected_detail_error);
                        assert_eq!(detail["id"], "new/item");
                        assert!(!store.accept(&owner, &message, Some("context-dispatch"), "worker"));
                        assert!(!store.accept(&owner, &message, Some("context-other"), "main"));
                        assert!(store.accept(&owner, &message, Some("context-dispatch"), "main"));
                        break;
                    }
                    _ => panic!("unexpected detail message"),
                }
            }
        }
        cmd_tx.send(UiCmd::RefreshContext("context-other".into(), "worker".into(), vec![], 0, 1, false)).unwrap();
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(owner.session_id, "context-other");
                assert_eq!(owner.agent_id, "worker");
                assert!(matches!(message.as_ref(), BackendMsg::ContextFailed(error) if error.contains("other context unavailable")));
                assert!(!store.accept(&owner, &message, Some("context-dispatch"), "main"));
                assert!(store.accept(&owner, &message, Some("context-other"), "worker"));
                break;
            }
        }
        drop(cmd_tx);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn production_new_skill_session_rebinds_activation_success_and_failure_to_created_owner() {
        for success in [true, false] {
            let session_id = if success { "created-skill-success" } else { "created-skill-failure" };
            let (listener, http) = loopback();
            let server = std::thread::spawn(move || {
                initialize_dispatcher(&listener);
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with("GET /api/v1/workspaces?hosts=include HTTP/1.1\r\n"));
                respond(stream, json!({ "code": 0, "data": { "items": [] } }));
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with("POST /api/v1/sessions HTTP/1.1\r\n"));
                respond(stream, json!({ "code": 0, "data": { "id": session_id } }));
                for _ in 0..2 {
                    let (stream, headers, _) = request(&listener);
                    assert!(headers.starts_with("GET /api/v1/sessions?"));
                    respond(stream, json!({ "code": 0, "data": { "items": [] } }));
                }
                let (stream, headers, body) = request(&listener);
                assert!(headers.starts_with(&format!("POST /api/v1/sessions/{session_id}/skills/owned%2Fskill:activate HTTP/1.1\r\n")));
                assert_eq!(body["path"], "/skills/owned");
                respond(stream, if success { json!({ "code": 0, "data": {} }) } else { json!({ "code": 40401, "msg": "skill unavailable" }) });
                if success {
                    let (stream, headers, _) = request(&listener);
                    assert!(headers.starts_with(&format!("GET /api/v1/sessions/{session_id}/agents/main/turns?page_size=10 HTTP/1.1\r\n")));
                    respond(stream, json!({ "code": 0, "data": { "turns": [], "has_more": false } }));
                }
                for _ in 0..2 {
                    let (stream, headers, _) = request(&listener);
                    assert!(headers.starts_with("GET /api/v1/sessions?"));
                    respond(stream, json!({ "code": 0, "data": { "items": [] } }));
                }
            });
            let (cmd_tx, cmd_rx) = channel();
            let (tx, rx) = channel();
            let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
            cmd_tx.send(UiCmd::NewSessionWithSkill("owned/skill".into(), "/skills/owned".into(), None, false, false, None)).unwrap();
            let mut created = false;
            let mut activation = false;
            let mut page = false;
            let mut store = SessionEventStore::default();
            while !activation || success && !page {
                match rx.recv_timeout(WAIT).unwrap() {
                    BackendMsg::Created(id) => {
                        assert_eq!(id, session_id);
                        created = true;
                    }
                    BackendMsg::Session(owner, message) => {
                        assert_eq!(owner.session_id, session_id);
                        assert_eq!(owner.agent_id, "main");
                        match message.as_ref() {
                            BackendMsg::Status(text) if text == "技能已激活" => { assert!(created && success); activation = true; }
                            BackendMsg::Failed(error) => { assert!(created && !success); assert!(error.contains("skill unavailable")); activation = true; }
                            BackendMsg::AgentPage(agent, _) => { assert!(created && success); assert_eq!(agent, "main"); page = true; }
                            BackendMsg::Status(_) => {}
                            _ => panic!("unexpected created-session message"),
                        }
                        assert!(!store.accept(&owner, &message, Some("another-selected-session"), "main"));
                    }
                    BackendMsg::Status(text) if text.contains("技能") => panic!("unowned activation status"),
                    BackendMsg::Failed(error) => panic!("unowned activation failure: {error}"),
                    _ => {}
                }
            }
            drop(cmd_tx);
            dispatcher.join().unwrap();
            server.join().unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn production_side_agent_pages_and_errors_keep_their_owner_and_reject_stale_snapshots() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = channel();
        let (release_tx, release_rx) = channel();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/side-owner/agents/side-worker/turns?page_size=10 HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(WAIT).unwrap();
            respond(stream, json!({ "code": 0, "data": { "turns": [], "has_more": false } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/side-owner/agents/side-worker/turns?page_size=10 HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "turns": [], "has_more": false } }));
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/sessions/side-owner:cancel HTTP/1.1\r\n"));
            assert_eq!(body["agent_id"], "side-worker");
            respond(stream, json!({ "code": 40901, "msg": "side cancel unavailable" }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/sessions/side-owner/agents/side-worker/turns?page_size=10 HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 40401, "msg": "side page unavailable" }));
        });
        let (cmd_tx, cmd_rx) = channel();
        let (tx, rx) = channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        cmd_tx.send(UiCmd::SideChatRefresh("side-owner".into(), "side-worker".into())).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        fanout_pending_apply(&json!({ "type": "turn.started", "session_id": "side-owner", "agent_id": "side-worker" }), "side-owner");
        release_tx.send(()).unwrap();
        let mut store = SessionEventStore::default();
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(owner.session_id, "side-owner");
                assert_eq!(owner.agent_id, "side-worker");
                assert!(matches!(message.as_ref(), BackendMsg::SidePage(_)));
                assert!(!owner.is_live());
                assert!(!store.accept(&owner, &message, Some("side-owner"), "main"));
                break;
            }
        }
        cmd_tx.send(UiCmd::SideChatRefresh("side-owner".into(), "side-worker".into())).unwrap();
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert!(owner.is_live());
                assert!(matches!(message.as_ref(), BackendMsg::SidePage(_)));
                assert!(!store.accept(&owner, &message, Some("other-selected"), "main"));
                assert!(store.sessions["side-owner"].views.contains_key("side-worker"));
                assert!(!store.sessions["side-owner"].views.contains_key("main"));
                break;
            }
        }
        for (command, expected) in [
            (UiCmd::SideChatCancel("side-owner".into(), "side-worker".into()), "side cancel unavailable"),
            (UiCmd::SideChatRefresh("side-owner".into(), "side-worker".into()), "side page unavailable"),
        ] {
            cmd_tx.send(command).unwrap();
            loop {
                if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                    assert_eq!(owner.session_id, "side-owner");
                    assert_eq!(owner.agent_id, "side-worker");
                    assert!(matches!(message.as_ref(), BackendMsg::SideStatus(error) if error.contains(expected)));
                    assert!(!store.accept(&owner, &message, Some("other-selected"), "main"));
                    assert!(store.accept(&owner, &message, Some("side-owner"), "main"));
                    break;
                }
            }
        }
        drop(cmd_tx);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn superseded_creation_commit_preserves_dispatcher_current_and_ws_generation() {
        let (_listener, http) = loopback();
        for command in [
            UiCmd::NewSession(false, false, None), UiCmd::NewSessionIn("/workspace".into(), false, false, None),
            UiCmd::NewSessionWithText("draft".into(), vec![], vec![], false, false, None),
            UiCmd::NewSessionWithSkill("skill".into(), "/skill".into(), Some("args".into()), false, false, None),
            UiCmd::ForkSession("source".into()), UiCmd::ForkSessionFrom("source".into(), 2), UiCmd::WorktreeOpenSession("/tree".into()),
        ] {
            let (commands, requests) = channel();
            let commands = DesktopCommandSender::new(commands);
            commands.send(command).unwrap();
            let (navigation, _, _) = requests.recv().unwrap().into_owned_command();
            commands.send(UiCmd::OpenSession("latest-b".into())).unwrap();
            let (messages, received) = channel();
            let tx = SessionBackendSender::new(messages, None);
            let generation = Arc::new(AtomicU64::new(7));
            let mut current = Some("latest-b".to_string());
            assert!(!navigate_created_session(&http, &mut current, &generation, &tx, navigation.as_ref(), "late-created"));
            assert_eq!(current.as_deref(), Some("latest-b"));
            assert_eq!(generation.load(Ordering::SeqCst), 7);
            assert!(received.try_recv().is_err());
        }
    }

    #[core::prelude::v1::test]
    fn created_result_carries_navigation_generation_until_ui_consumes_it() {
        let (_listener, http) = loopback();
        http.host_router.setSessionHost("fresh-created", "not-ready");
        let (commands, requests) = channel();
        let commands = DesktopCommandSender::new(commands);
        commands.send(UiCmd::NewSession(false, false, None)).unwrap();
        let (navigation, _, _) = requests.recv().unwrap().into_owned_command();
        let (messages, received) = channel();
        let tx = SessionBackendSender::new(messages, None);
        let generation = Arc::new(AtomicU64::new(0));
        let mut current = Some("source".to_string());
        assert!(navigate_created_session(&http, &mut current, &generation, &tx, navigation.as_ref(), "fresh-created"));
        let BackendMsg::Session(owner, message) = received.recv_timeout(WAIT).unwrap() else { panic!("created result lost navigation owner"); };
        assert!(matches!(message.as_ref(), BackendMsg::Created(id) if id == "fresh-created"));
        assert_eq!(current.as_deref(), Some("fresh-created"));
        assert!(owner.is_live());
        commands.send(UiCmd::OpenSession("latest-b".into())).unwrap();
        generation.fetch_add(1, Ordering::SeqCst);
        assert!(!owner.is_live());
    }

    #[core::prelude::v1::test]
    fn production_delayed_created_commands_preserve_newer_navigation_and_text_skill_effects() {
        for mode in ["new", "workspace", "text", "skill", "worktree", "fork", "fork-from"] {
            let command = match mode {
                "new" => UiCmd::NewSession(false, false, None),
                "workspace" => UiCmd::NewSessionIn("/workspace".into(), false, false, None),
                "text" => UiCmd::NewSessionWithText("keep draft text".into(), vec![], vec![("owned".into(), "/skills/owned".into(), "keep args".into())], false, false, None),
                "skill" => UiCmd::NewSessionWithSkill("owned".into(), "/skills/owned".into(), Some("keep args".into()), false, false, None),
                "worktree" => UiCmd::WorktreeOpenSession("/tree".into()),
                "fork" => UiCmd::ForkSession("source".into()),
                _ => UiCmd::ForkSessionFrom("source".into(), 17),
            };
            let (listener, http) = loopback();
            let (started_tx, started_rx) = channel();
            let (release_tx, release_rx) = channel();
            let server = std::thread::spawn(move || {
                initialize_dispatcher(&listener);
                if matches!(mode, "new" | "workspace" | "text" | "skill") {
                    let (stream, headers, _) = request(&listener);
                    assert!(headers.starts_with("GET /api/v1/workspaces?hosts=include HTTP/1.1\r\n"));
                    respond(stream, json!({ "code": 0, "data": { "items": [] } }));
                }
                let (stream, headers, body) = request(&listener);
                if mode.starts_with("fork") {
                    assert!(headers.starts_with("POST /api/v1/sessions/source:fork HTTP/1.1\r\n"));
                    if mode == "fork-from" { assert_eq!(body["turn_index"], 17); }
                } else { assert!(headers.starts_with("POST /api/v1/sessions HTTP/1.1\r\n")); }
                started_tx.send(()).unwrap();
                release_rx.recv_timeout(WAIT).unwrap();
                respond(stream, json!({ "code": 0, "data": { "id": "late-created" } }));
                let mut text_submitted = false;
                let mut skill_activated = false;
                loop {
                    let (stream, headers, body) = request(&listener);
                    let path = headers.split_whitespace().nth(1).unwrap();
                    let data = if path.starts_with("/api/v1/sessions?") {
                        json!({ "items": [] })
                    } else if path == "/api/v1/sessions/late-created/skills/owned:activate" {
                        assert_eq!(body["path"], "/skills/owned");
                        assert_eq!(body["args"], "keep args");
                        skill_activated = true;
                        json!({})
                    } else if path == "/api/v1/sessions/late-created/prompts" && headers.starts_with("POST ") {
                        assert!(body["content"].as_array().unwrap().iter().any(|part| part["text"] == "keep draft text"));
                        assert_eq!(body["skills"][0]["name"], "owned");
                        text_submitted = true;
                        json!({ "status": "accepted" })
                    } else if path.ends_with("/prompts") {
                        json!({ "queued": [] })
                    } else if path.ends_with(":wait") {
                        json!({ "session": { "activity": "idle" }, "pending_interactions": [] })
                    } else if path.contains("/agents/main/turns?") {
                        json!({ "turns": [], "has_more": false })
                    } else if path == "/api/v1/sessions/latest-b" {
                        json!({ "id": "latest-b", "agents": ["main"] })
                    } else if path.ends_with("/title/generate") {
                        json!({})
                    } else if path == "/api/v1/sessions/navigation-barrier/profile" {
                        respond(stream, json!({ "code": 50019, "msg": "navigation barrier" }));
                        break;
                    } else { panic!("unexpected navigation request: {headers}"); };
                    respond(stream, json!({ "code": 0, "data": data }));
                }
                assert_eq!(text_submitted, mode == "text");
                assert_eq!(skill_activated, mode == "skill");
            });
            let (commands, cmd_rx) = channel();
            let commands = DesktopCommandSender::new(commands);
            let (tx, rx) = channel();
            let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
            commands.send(command).unwrap();
            started_rx.recv_timeout(WAIT).unwrap();
            commands.send(UiCmd::OpenSession("latest-b".into())).unwrap();
            commands.send(UiCmd::SetModes("navigation-barrier".into(), Some(false), None)).unwrap();
            release_tx.send(()).unwrap();
            let mut latest_page = false;
            loop {
                match rx.recv_timeout(WAIT).unwrap() {
                    BackendMsg::Created(_) => panic!("unowned late creation stole navigation"),
                    BackendMsg::Session(owner, message) => match message.as_ref() {
                        BackendMsg::Created(_) => panic!("superseded creation emitted a navigation result"),
                        BackendMsg::AgentPage(_, _) if owner.session_id == "latest-b" => latest_page = true,
                        BackendMsg::Failed(error) if owner.session_id == "navigation-barrier" => {
                            assert!(error.contains("navigation barrier"));
                            break;
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            assert!(latest_page);
            drop(commands);
            dispatcher.join().unwrap();
            server.join().unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn production_interaction_failures_settle_the_captured_owner_and_allow_feedback_retry() {
        let commands_and_bodies = [
            (UiCmd::Approve("owned-0".into(), true), json!({ "kind": "approval", "decision": "approved" })),
            (UiCmd::ApproveFeedback("owned-1".into(), "keep feedback".into()), json!({ "kind": "approval", "decision": "rejected", "feedback": "keep feedback" })),
            (UiCmd::ApproveSession("owned-2".into()), json!({ "kind": "approval", "decision": "approved", "scope": "session" })),
            (UiCmd::ApproveExt("owned-3".into(), false, Some("keep plan feedback".into()), Some("Revise".into())), json!({ "kind": "approval", "decision": "rejected", "feedback": "keep plan feedback", "selected_label": "Revise" })),
            (UiCmd::QuestionAnswer("owned-4".into(), json!({ "q": { "kind": "other", "text": "keep answer" } }), "manual".into()), json!({ "kind": "question", "answers": { "q": { "kind": "other", "text": "keep answer" } }, "method": "manual" })),
            (UiCmd::QuestionDismiss("owned-5".into()), json!({ "kind": "question", "dismissed": true })),
        ];
        let expected: Vec<_> = commands_and_bodies.iter().map(|(_, body)| body.clone()).collect();
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            for (index, expected) in expected.iter().enumerate() {
                let (stream, headers, body) = request(&listener);
                assert!(headers.starts_with(&format!("POST /api/v1/sessions/interaction-owned-retry/interactions/owned-{index} HTTP/1.1\r\n")));
                assert_eq!(&body, expected);
                respond(stream, json!({ "code": 50019, "msg": "retry this interaction" }));
            }
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/sessions/interaction-owned-retry/interactions/owned-1 HTTP/1.1\r\n"));
            assert_eq!(body["feedback"], "keep feedback");
            respond(stream, json!({ "code": 0, "data": {} }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/sessions/interaction-owned-retry:wait HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "pending_interactions": [{ "interaction_id": "remaining", "kind": "approval", "agent_id": "worker", "request": {} }] } }));
        });
        let (commands, cmd_rx) = channel();
        let commands = DesktopCommandSender::new(commands).session("interaction-owned-retry");
        let (tx, rx) = channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        for (index, (command, body)) in commands_and_bodies.into_iter().enumerate() {
            commands.send(command).unwrap();
            loop {
                if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                    let BackendMsg::InteractionSettled(reply) = message.as_ref() else { continue; };
                    assert_eq!(owner.session_id, "interaction-owned-retry");
                    assert!(owner.agent_id.is_empty());
                    assert_eq!(reply.interaction_id, format!("owned-{index}"));
                    assert!(reply.result.as_ref().unwrap_err().contains("retry this interaction"));
                    assert_eq!(reply.feedback.as_deref(), body.get("feedback").and_then(Value::as_str));
                    let pending = ApprovalInfo { iid: reply.interaction_id.clone(), kind: body["kind"].as_str().unwrap().into(), summary: String::new(), agent_id: "worker".into(), request: json!({}) };
                    let mut store = SessionEventStore::default();
                    store.record(&owner, &BackendMsg::Approval(Some(pending.clone())));
                    assert!(!store.accept(&owner, &message, Some("another-selected-session"), "main"));
                    assert!(store.accept(&owner, &message, Some("interaction-owned-retry"), "worker"));
                    let mut busy = true;
                    let mut action = "feedback".to_string();
                    let mut question_busy = "answer".to_string();
                    assert!(reply.settle_pending(Some(&pending), &mut busy, &mut action, &mut question_busy));
                    assert!(!busy && action.is_empty() && question_busy.is_empty());
                    assert_eq!(store.sessions["interaction-owned-retry"].interactions.len(), 1);
                    break;
                }
            }
        }
        commands.send(UiCmd::ApproveFeedback("owned-1".into(), "keep feedback".into())).unwrap();
        let mut settled = false;
        loop {
            if let BackendMsg::Session(owner, message) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(owner.session_id, "interaction-owned-retry");
                match message.as_ref() {
                    BackendMsg::InteractionSettled(reply) => { assert!(reply.result.is_ok()); settled = true; }
                    BackendMsg::PendingInteractions(infos) if infos.iter().any(|info| info.iid == "remaining") => break,
                    _ => {}
                }
            }
        }
        assert!(settled);
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    fn workspace_trust_reply(rx: &Receiver<BackendMsg>) -> WorkspaceTrustReply {
        loop {
            if let BackendMsg::WorkspaceTrust(reply) = rx.recv_timeout(WAIT).unwrap() { return reply; }
        }
    }

    #[core::prelude::v1::test]
    fn workspace_trust_production_dispatcher_registers_only_after_explicit_grant() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            for _ in 0..3 {
                let (stream, headers, body) = request(&listener);
                assert!(headers.starts_with("GET /api/v1/workspaces HTTP/1.1\r\n"));
                assert!(body.is_null());
                respond(stream, json!({ "code": 0, "data": { "items": [] } }));
            }
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/workspaces HTTP/1.1\r\n"));
            assert_eq!(body["root"], "/first-project");
            assert!(body["idempotency_key"].as_str().unwrap().starts_with("desktop-trust-"));
            assert!(body["idempotency_key"].as_str().unwrap().len() <= 200);
            respond(stream, json!({ "code": 0, "data": { "id": "first/id", "root": "/first-project", "kind": "managed" } }));
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/workspaces/first%2Fid/trust HTTP/1.1\r\n"));
            assert_eq!(body, json!({}));
            respond(stream, json!({ "code": 0, "data": { "trusted": true } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/workspaces/first%2Fid/untrust HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "trusted": false } }));
        });
        let (commands, command_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(command_rx, tx, http, None));
        let target = WorkspaceTrustTarget::new("/first-project".into(), None, None);
        let mut cache = WorkspaceTrustState::default();
        for trusted in [None, Some(false), Some(true)] {
            let request = cache.begin(target.clone()).unwrap();
            let command = match trusted {
                Some(value) => UiCmd::SetWorkspaceTrust(request.clone(), value),
                None => UiCmd::FetchWorkspaceTrust(request.clone()),
            };
            commands.send(command).unwrap();
            let reply = workspace_trust_reply(&rx);
            assert_eq!(reply.request, request);
            assert_eq!(reply.result, Ok(trusted == Some(true)));
            assert_eq!(reply.workspace_id.as_deref(), (trusted == Some(true)).then_some("first/id"));
            assert!(cache.settle(&reply));
            assert!(cache.pending.is_empty());
        }
        assert_eq!(cache.trusted.get(&cache.key(&target)), Some(&true));
        let registered = WorkspaceTrustTarget::new(target.root.clone(), Some("first/id".into()), None);
        assert_eq!(cache.key(&registered), cache.key(&target));
        commands.send(UiCmd::SetWorkspaceTrust(cache.begin(registered).unwrap(), false)).unwrap();
        assert!(cache.settle(&workspace_trust_reply(&rx)));
        assert_eq!(cache.trusted.get(&cache.key(&target)), Some(&false));
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn workspace_trust_production_dispatcher_preserves_read_and_registration_failures() {
        let cases = vec![
            (None, vec![None]),
            (None, vec![Some(json!({ "code": 50001, "msg": "fixture read failure" }))]),
            (None, vec![Some(json!({ "code": 0, "data": {} }))]),
            (Some(true), vec![Some(json!({ "code": 0, "data": { "items": [] } })), Some(json!({ "code": 40407, "msg": "fixture directory missing" }))]),
            (Some(true), vec![Some(json!({ "code": 0, "data": { "items": [] } })), Some(json!({ "code": 0, "data": { "id": "unexpected", "root": "/other" } }))]),
            (Some(true), vec![Some(json!({ "code": 0, "data": { "items": [] } })), Some(json!({ "code": 0, "data": { "root": "/failed-project" } }))]),
        ];
        for (trusted, responses) in cases {
            let (listener, http) = loopback();
            let server = std::thread::spawn(move || {
                initialize_dispatcher(&listener);
                for (index, response) in responses.into_iter().enumerate() {
                    let (stream, headers, _) = request(&listener);
                    let method = if index == 0 { "GET" } else { "POST" };
                    assert!(headers.starts_with(&format!("{method} /api/v1/workspaces HTTP/1.1\r\n")));
                    match response {
                        Some(response) => respond(stream, response),
                        None => drop(stream),
                    }
                }
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with("GET /api/v1/config HTTP/1.1\r\n"));
                respond(stream, json!({ "code": 0, "data": {} }));
            });
            let (commands, command_rx) = std::sync::mpsc::channel();
            let (tx, rx) = std::sync::mpsc::channel();
            let dispatcher = std::thread::spawn(move || backend_thread_connected(command_rx, tx, http, None));
            let target = WorkspaceTrustTarget::new("/failed-project".into(), None, None);
            let mut cache = WorkspaceTrustState::default();
            let request = cache.begin(target.clone()).unwrap();
            commands.send(match trusted {
                Some(value) => UiCmd::SetWorkspaceTrust(request, value),
                None => UiCmd::FetchWorkspaceTrust(request),
            }).unwrap();
            let reply = workspace_trust_reply(&rx);
            assert!(!reply.result.as_ref().unwrap_err().is_empty());
            assert!(cache.settle(&reply));
            assert!(cache.trusted.get(&target.key()).is_none());
            assert!(cache.errors.contains_key(&target.key()));
            assert!(cache.pending.is_empty());
            assert!(cache.begin(target).is_some());
            commands.send(UiCmd::ConfigModelsFetch).unwrap();
            loop { if matches!(rx.recv_timeout(WAIT).unwrap(), BackendMsg::ConfigModels(_)) { break; } }
            drop(commands);
            dispatcher.join().unwrap();
            server.join().unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn workspace_trust_production_dispatcher_requires_boolean_responses_and_retries() {
        let outcomes = vec![
            (None, json!({ "code": 40408, "msg": "fixture workspace missing" }), None),
            (None, json!({ "code": 0, "data": {} }), None),
            (Some(true), json!({ "code": 0, "data": {} }), None),
            (Some(true), json!({ "code": 0, "data": { "trusted": "true" } }), None),
            (Some(true), json!({ "code": 0, "data": { "trusted": false } }), Some(false)),
            (Some(true), json!({ "code": 0, "data": { "trusted": true } }), Some(true)),
            (Some(false), json!({ "code": 0, "data": {} }), None),
            (None, json!({ "code": 0, "data": { "trusted": false } }), Some(false)),
        ];
        let (listener, http) = loopback();
        let responses = outcomes.clone();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            for (trusted, response, _) in responses {
                let (stream, headers, body) = request(&listener);
                let method = if trusted.is_some() { "POST" } else { "GET" };
                let suffix = if trusted == Some(false) { "untrust" } else { "trust" };
                assert!(headers.starts_with(&format!("{method} /api/v1/workspaces/explicit%2Fid/{suffix} HTTP/1.1\r\n")));
                assert_eq!(body, if trusted.is_some() { json!({}) } else { Value::Null });
                respond(stream, response);
            }
        });
        let (commands, command_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(command_rx, tx, http, None));
        let target = WorkspaceTrustTarget::new("/explicit-project".into(), Some("explicit/id".into()), None);
        let mut cache = WorkspaceTrustState::default();
        for (trusted, _, expected) in outcomes {
            let request = cache.begin(target.clone()).unwrap();
            commands.send(match trusted {
                Some(value) => UiCmd::SetWorkspaceTrust(request.clone(), value),
                None => UiCmd::FetchWorkspaceTrust(request.clone()),
            }).unwrap();
            let reply = workspace_trust_reply(&rx);
            assert_eq!(reply.request, request);
            assert!(cache.settle(&reply));
            assert!(cache.pending.is_empty());
            match expected {
                Some(value) => {
                    assert_eq!(reply.result, Ok(value));
                    assert_eq!(cache.trusted.get(&target.key()), Some(&value));
                    assert!(!cache.errors.contains_key(&target.key()));
                }
                None => {
                    assert!(reply.result.is_err());
                    assert!(!cache.trusted.contains_key(&target.key()));
                    assert!(cache.errors.contains_key(&target.key()));
                }
            }
        }
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn workspace_trust_production_dispatcher_isolates_same_root_hosts_and_late_replies() {
        let (listener, http) = loopback();
        http.host_router.setWorkspaceHost("shared/id", "host/1");
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (local, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/workspaces/shared%2Fid/trust HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            let (remote, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/hosts/host%2F1/proxy/api/v1/workspaces/shared%2Fid/trust HTTP/1.1\r\n"));
            respond(remote, json!({ "code": 0, "data": { "trusted": false } }));
            release_rx.recv_timeout(WAIT).unwrap();
            respond(local, json!({ "code": 0, "data": { "trusted": true } }));
            let (remote, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host%2F1/proxy/api/v1/workspaces/shared%2Fid/trust HTTP/1.1\r\n"));
            respond(remote, json!({ "code": 0, "data": { "trusted": true } }));
            let (local, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/workspaces/shared%2Fid/untrust HTTP/1.1\r\n"));
            respond(local, json!({ "code": 0, "data": { "trusted": false } }));
        });
        let (commands, command_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(command_rx, tx, http, None));
        let local = WorkspaceTrustTarget::new("/same-root".into(), Some("shared/id".into()), None);
        let remote = WorkspaceTrustTarget::new("/same-root".into(), Some("shared/id".into()), Some("host/1".into()));
        let mut cache = WorkspaceTrustState::default();
        commands.send(UiCmd::FetchWorkspaceTrust(cache.begin(local.clone()).unwrap())).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        commands.send(UiCmd::FetchWorkspaceTrust(cache.begin(remote.clone()).unwrap())).unwrap();
        let remote_reply = workspace_trust_reply(&rx);
        assert_eq!(remote_reply.request.target, remote);
        assert!(cache.settle(&remote_reply));
        assert_eq!(cache.trusted.get(&remote.key()), Some(&false));
        assert!(cache.pending.contains_key(&local.key()));
        release_tx.send(()).unwrap();
        let late_local = workspace_trust_reply(&rx);
        assert_eq!(late_local.request.target, local);
        assert!(cache.settle(&late_local));
        assert_eq!(cache.trusted.get(&local.key()), Some(&true));
        assert_eq!(cache.trusted.get(&remote.key()), Some(&false));
        commands.send(UiCmd::SetWorkspaceTrust(cache.begin(remote.clone()).unwrap(), true)).unwrap();
        assert!(cache.settle(&workspace_trust_reply(&rx)));
        let revoke = cache.begin(local.clone()).unwrap();
        assert!(!cache.settle(&late_local));
        assert_eq!(cache.pending.get(&local.key()), Some(&revoke.seq));
        commands.send(UiCmd::SetWorkspaceTrust(revoke, false)).unwrap();
        assert!(cache.settle(&workspace_trust_reply(&rx)));
        assert_eq!(cache.trusted.get(&local.key()), Some(&false));
        assert_eq!(cache.trusted.get(&remote.key()), Some(&true));
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn workspace_trust_production_dispatcher_registers_remote_roots_on_the_captured_host() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/hosts/host%2F2/proxy/api/v1/workspaces HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "items": [] } }));
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host%2F2/proxy/api/v1/workspaces HTTP/1.1\r\n"));
            assert_eq!(body["root"], "/same-root");
            respond(stream, json!({ "code": 0, "data": { "id": "remote/id", "root": "/same-root" } }));
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host%2F2/proxy/api/v1/workspaces/remote%2Fid/trust HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "trusted": true } }));
        });
        let (commands, command_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(command_rx, tx, http, None));
        let target = WorkspaceTrustTarget::new("/same-root".into(), None, Some("host/2".into()));
        let mut cache = WorkspaceTrustState::default();
        commands.send(UiCmd::SetWorkspaceTrust(cache.begin(target.clone()).unwrap(), true)).unwrap();
        let reply = workspace_trust_reply(&rx);
        assert_eq!(reply.request.target, target);
        assert_eq!(reply.workspace_id.as_deref(), Some("remote/id"));
        assert_eq!(reply.result, Ok(true));
        assert!(cache.settle(&reply));
        assert_eq!(cache.trusted.get(&cache.key(&target)), Some(&true));
        assert!(!cache.trusted.contains_key(&WorkspaceTrustTarget::new(target.root, None, None).key()));
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn feedback_dispatcher_keeps_delayed_turn_global_and_retry_results_owned() {
        let (listener, http) = loopback();
        let (first_started, first_ready) = channel();
        let (release_first, wait_first) = channel();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let authorize = |listener: &TcpListener| {
                let (stream, headers, _) = request(listener);
                assert!(headers.starts_with("GET /api/v1/oauth/userinfo HTTP/1.1\r\n"));
                respond(stream, json!({ "code": 0, "data": { "kind": "ok", "userInfo": { "userId": "feedback-user" } } }));
            };
            authorize(&listener);
            let (held, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/feedback HTTP/1.1\r\n"));
            assert_eq!(body["session_id"], "feedback-a");
            assert_eq!(body["turn_id"], "turn-a");
            assert_eq!(body["reply_id"], "reply-a");
            assert_eq!(body["rating"], "up");
            first_started.send(()).unwrap();
            authorize(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["kind"], "global");
            assert_eq!(body["content"], "global feedback");
            respond(stream, json!({ "code": 0, "data": { "feedback_id": 200 } }));
            authorize(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["session_id"], "feedback-b");
            respond(stream, json!({ "code": 0, "data": { "feedback_id": 300 } }));
            wait_first.recv_timeout(WAIT).unwrap();
            respond(held, json!({ "code": 0, "data": { "feedback_id": 100 } }));
            authorize(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["session_id"], "feedback-failed");
            respond(stream, json!({ "code": 40999, "msg": "retry feedback creation" }));
            authorize(&listener);
            let (stream, _, body) = request(&listener);
            assert_eq!(body["session_id"], "feedback-failed");
            respond(stream, json!({ "code": 0, "data": { "feedback_id": 400 } }));
        });
        let (commands, requests) = channel();
        let (messages, replies) = channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(requests, messages, http, None));
        let next_feedback = |replies: &Receiver<BackendMsg>| loop {
            let message = replies.recv_timeout(WAIT).unwrap();
            if matches!(&message, BackendMsg::FeedbackCreated(..) | BackendMsg::FeedbackUpdated(..) | BackendMsg::FeedbackFailed(..)) { break message; }
        };
        let mut state = NativeFeedbackState::default();
        let target_a = NativeFeedbackTarget::Turn { session_id: "feedback-a".into(), turn_id: "turn-a".into(), reply_id: "reply-a".into() };
        let target_b = NativeFeedbackTarget::Turn { session_id: "feedback-b".into(), turn_id: "turn-b".into(), reply_id: "reply-b".into() };
        let a = state.begin_turn(target_a.clone(), "up", None).unwrap();
        commands.send(UiCmd::TurnFeedback(a.clone())).unwrap();
        first_ready.recv_timeout(WAIT).unwrap();
        let global = state.begin_global(None, None).unwrap();
        commands.send(UiCmd::SubmitFeedback(global.clone(), "global feedback".into(), false, "other".into())).unwrap();
        let BackendMsg::FeedbackCreated(reply, id) = next_feedback(&replies) else { panic!("global feedback lost its result"); };
        assert_eq!(reply.target, global.target);
        assert_eq!(reply.generation, global.generation);
        assert_eq!(id, 200);
        assert!(state.created(&reply, id, std::time::Instant::now()));
        let b = state.begin_turn(target_b.clone(), "down", None).unwrap();
        commands.send(UiCmd::TurnFeedback(b.clone())).unwrap();
        let BackendMsg::FeedbackCreated(reply, id) = next_feedback(&replies) else { panic!("turn-b feedback lost its result"); };
        assert_eq!(reply.target, target_b);
        assert_eq!(id, 300);
        assert!(state.created(&reply, id, std::time::Instant::now()));
        release_first.send(()).unwrap();
        let BackendMsg::FeedbackCreated(reply, id) = next_feedback(&replies) else { panic!("delayed turn-a feedback lost its result"); };
        assert_eq!(reply.target, target_a);
        assert_eq!(reply.generation, a.generation);
        assert_eq!(id, 100);
        assert!(state.created(&reply, id, std::time::Instant::now()));
        assert_eq!(state.entry(&target_a).unwrap().feedback_id, Some(100));
        assert_eq!(state.entry(&target_b).unwrap().feedback_id, Some(300));
        assert_eq!(state.global.as_ref().unwrap().feedback_id, Some(200));
        let target_failed = NativeFeedbackTarget::Turn { session_id: "feedback-failed".into(), turn_id: "turn-failed".into(), reply_id: "reply-failed".into() };
        let failed = state.begin_turn(target_failed.clone(), "down", None).unwrap();
        commands.send(UiCmd::TurnFeedback(failed.clone())).unwrap();
        let BackendMsg::FeedbackFailed(reply, prior_cancelled, error) = next_feedback(&replies) else { panic!("feedback failure lost its owner"); };
        assert_eq!(reply.target, target_failed);
        assert_eq!(reply.generation, failed.generation);
        assert!(error.contains("retry feedback creation"));
        assert!(state.failed(&reply, prior_cancelled, error));
        let retry = state.begin_turn(target_failed.clone(), "down", None).unwrap();
        commands.send(UiCmd::TurnFeedback(retry.clone())).unwrap();
        let BackendMsg::FeedbackCreated(reply, id) = next_feedback(&replies) else { panic!("feedback retry lost its owner"); };
        assert_eq!(reply.generation, retry.generation);
        assert_eq!(id, 400);
        assert!(state.created(&reply, id, std::time::Instant::now()));
        drop(commands);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    fn initialize_dispatcher(listener: &TcpListener) {
        for _ in 0..2 {
            let (stream, headers, _) = request(listener);
            assert!(headers.starts_with("GET /api/v1/sessions?"));
            respond(stream, json!({ "code": 0, "data": { "items": [] } }));
        }
        for endpoint in ["meta", "models"] {
            let (stream, headers, _) = request(listener);
            assert!(headers.starts_with(&format!("GET /api/v1/{endpoint} HTTP/1.1\r\n")));
            respond(stream, json!({ "code": 0, "data": { "items": [] } }));
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let path = std::env::current_dir().unwrap().join(format!(".tmp-backend-{}-{}", std::process::id(), random_hex16()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    struct OwnedTestChild {
        child: Option<Child>,
        stdout: BufReader<std::process::ChildStdout>,
    }

    impl Drop for OwnedTestChild {
        fn drop(&mut self) {
            if let Some(child) = self.child.as_mut() {
                if child.try_wait().ok().flatten().is_none() { let _ = child.kill(); }
                let _ = child.wait();
            }
        }
    }

    fn owned_child_command(mode: &str, cwd: &Path) -> Command {
        let executable = BackendExecutable {
            command: std::env::current_exe().unwrap().to_string_lossy().to_string(),
            args: vec!["backend_owned_child_fixture".into(), "--nocapture".into(), "--test-threads=1".into()],
            cwd: cwd.to_string_lossy().to_string(),
        };
        let mut command = backend_launch_command(&executable);
        command.env("KIMI_DESKTOP_OWNED_TEST", mode).stderr(Stdio::null());
        command
    }

    fn owned_child(mode: &str, cwd: &Path) -> OwnedTestChild {
        let mut child = owned_child_command(mode, cwd).spawn().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        loop {
            let mut line = String::new();
            assert!(stdout.read_line(&mut line).unwrap() > 0, "owned child exited before ready");
            if line.starts_with("OWNED_READY:") {
                assert_eq!(line.trim_end().strip_prefix("OWNED_READY:").unwrap(), cwd.to_string_lossy());
                break;
            }
        }
        OwnedTestChild { child: Some(child), stdout }
    }

    #[core::prelude::v1::test]
    fn backend_owned_child_fixture() {
        let Ok(mode) = std::env::var("KIMI_DESKTOP_OWNED_TEST") else {
            eprintln!("backend_owned_child_fixture runs only in an owned child subprocess");
            return;
        };
        println!("\nOWNED_READY:{}", std::env::current_dir().unwrap().display());
        std::io::stdout().flush().unwrap();
        if mode == "ignore" {
            std::thread::sleep(Duration::from_secs(30));
            return;
        }
        for line in std::io::stdin().lock().lines() {
            let line = line.unwrap();
            if line == ENGINE_STOP_COMMAND.trim_end() {
                println!("OWNED_ENGINE_STOPPED");
                std::io::stdout().flush().unwrap();
                return;
            }
        }
        panic!("owned child stdin closed before engine.stop");
    }

    #[core::prelude::v1::test]
    fn backend_launcher_resolves_dev_assets_before_switching_to_app_directory() {
        let scratch = Scratch::new();
        let app = scratch.0.join("apps").join("desktop");
        let assets = app.join("desktop-dist");
        std::fs::create_dir_all(app.join("src").join("backend")).unwrap();
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(app.join("src").join("backend").join("entry.ts"), "export {};").unwrap();
        std::fs::write(assets.join("index.html"), "<!doctype html>").unwrap();
        let cwd = std::env::current_dir().unwrap();
        let relative_app = app.strip_prefix(&cwd).unwrap();
        let executable = resolve_backend_executable_with(false, None, false, cfg!(windows), "unused", &relative_app.to_string_lossy(), None, Path::exists).unwrap();
        assert_eq!(executable.command, "bun");
        let command = backend_launch_command(&executable);
        let value = command.get_envs().find(|(key, _)| *key == "KIMI_DESKTOP_WEB_ASSETS").and_then(|(_, value)| value).unwrap();
        let resolved = Path::new(value);
        assert!(resolved.is_absolute());
        assert_eq!(resolved, std::fs::canonicalize(&assets).unwrap());
        assert!(resolved.join("index.html").is_file());
    }

    #[core::prelude::v1::test]
    fn backend_launcher_resolves_packaged_assets_from_resources_directory() {
        let scratch = Scratch::new();
        let resources = scratch.0.join("resources");
        let assets = resources.join("desktop-dist");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::create_dir(resources.join("backend")).unwrap();
        std::fs::write(assets.join("index.html"), "<!doctype html>").unwrap();
        let executable = resolve_backend_executable_with(false, None, true, cfg!(windows), &resources.to_string_lossy(), "unused", None, |_| true).unwrap();
        let command = backend_launch_command(&executable);
        let value = command.get_envs().find(|(key, _)| *key == "KIMI_DESKTOP_WEB_ASSETS").and_then(|(_, value)| value).unwrap();
        assert_eq!(Path::new(value), std::fs::canonicalize(&assets).unwrap());
        assert_eq!(backend_web_assets_dir(&resources.join("backend")), Some(std::fs::canonicalize(&assets).unwrap()));
    }

    #[core::prelude::v1::test]
    fn backend_launcher_preserves_platform_args_cwd_and_piped_engine_stop() {
        for windows in [false, true] {
            let executable = resolve_backend_executable_with(false, None, true, windows, "/resources", "/app", None, |_| true).unwrap();
            assert!(executable.command.ends_with(if windows { "kimi-desktop-backend.exe" } else { "kimi-desktop-backend" }));
            assert_eq!(executable.cwd, "/resources");
        }
        let dev = resolve_backend_executable_with(false, None, false, false, "/resources", "/app", Some("custom-bun"), |_| true).unwrap();
        assert_eq!(dev.command, "custom-bun");
        assert_eq!(dev.args, vec![Path::new("/app").join("src").join("backend").join("entry.ts").to_string_lossy().to_string()]);
        let scratch = Scratch::new();
        let mut owned = owned_child("graceful", &scratch.0);
        stop_backend_child(owned.child.as_mut().unwrap()).unwrap();
        stop_backend_child(owned.child.as_mut().unwrap()).unwrap();
        assert!(owned.child.as_mut().unwrap().try_wait().unwrap().is_some());
        let mut output = String::new();
        owned.stdout.read_to_string(&mut output).unwrap();
        assert_eq!(output.matches("OWNED_ENGINE_STOPPED").count(), 1);
    }

    #[core::prelude::v1::test]
    fn backend_shutdown_force_reaps_only_its_owned_unresponsive_child() {
        let scratch = Scratch::new();
        let mut owned = owned_child("ignore", &scratch.0);
        stop_backend_child(owned.child.as_mut().unwrap()).unwrap();
        assert!(owned.child.as_mut().unwrap().try_wait().unwrap().is_some());
        stop_backend_child(owned.child.as_mut().unwrap()).unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_shutdown_stops_engine_even_when_dispatcher_is_waiting_elsewhere() {
        let scratch = Scratch::new();
        let mut owned = owned_child("graceful", &scratch.0);
        let child = Arc::new(std::sync::Mutex::new(owned.child.take().unwrap()));
        let control = BackendRunControl::default();
        *control.child.lock().unwrap() = Some(child.clone());
        control.begin_owned_shutdown();
        control.begin_owned_shutdown();
        control.finish_owned_shutdown();
        assert!(child.lock().unwrap().try_wait().unwrap().is_some());
        assert!(control.failure.lock().unwrap().is_none());
        let mut output = String::new();
        owned.stdout.read_to_string(&mut output).unwrap();
        assert_eq!(output.matches("OWNED_ENGINE_STOPPED").count(), 1);
    }

    #[core::prelude::v1::test]
    fn backend_shutdown_closes_inflight_http_and_joins_dispatcher_idempotently() {
        let (listener, http) = loopback();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (mut stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/config HTTP/1.1\r\n"));
            started_tx.send(()).unwrap();
            assert_closed(&mut stream);
        });
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (tx, _rx) = std::sync::mpsc::channel();
        let handle = backend_process_handle(move |control| backend_thread_connected_controlled(cmd_rx, tx, http, None, control));
        cmd_tx.send(UiCmd::ConfigModelsFetch).unwrap();
        started_rx.recv_timeout(WAIT).unwrap();
        handle.close().unwrap();
        handle.close().unwrap();
        assert!(handle.thread.lock().unwrap().is_none());
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_archive_restore_production_dispatcher_uses_resource_and_remote_batch_paths() {
        let (listener, http) = loopback();
        http.host_router.setSessionHost("remote/1", "host/1");
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let mut actions = 0;
            loop {
                let (stream, headers, body) = request(&listener);
                let path = headers.split_whitespace().nth(1).unwrap();
                if headers.starts_with("POST ") {
                    assert!(path.starts_with("/api/v1/hosts/host%2F1/proxy/api/v1/sessions"));
                    match actions {
                        0 => { assert!(path.ends_with("/remote%2F1:archive")); assert_eq!(body, json!({})); }
                        1 => { assert!(path.ends_with("/remote%2F1:restore")); assert_eq!(body, json!({})); }
                        2 => { assert!(path.ends_with("/sessions:archive")); assert_eq!(body["ids"], json!(["remote/1"])); }
                        3 => { assert!(path.ends_with("/sessions:restore")); assert_eq!(body["ids"], json!(["remote/1"])); }
                        _ => panic!("unexpected archive request"),
                    }
                    actions += 1;
                    respond(stream, json!({ "code": 0, "data": { "archived": true, "results": [{ "id": "remote/1", "ok": true }], "succeeded": 1, "failed": 0 } }));
                } else if path == "/api/v1/config" {
                    assert_eq!(actions, 4);
                    respond(stream, json!({ "code": 0, "data": { "archive_done": true } }));
                    break;
                } else {
                    respond(stream, json!({ "code": 0, "data": { "items": [] } }));
                }
            }
        });
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        for command in [UiCmd::ArchiveSession("remote/1".into()), UiCmd::RestoreSession("remote/1".into()), UiCmd::ArchiveSessions(vec!["remote/1".into()]), UiCmd::RestoreSessions(vec!["remote/1".into()]), UiCmd::ConfigModelsFetch] {
            cmd_tx.send(command).unwrap();
        }
        loop {
            if let BackendMsg::ConfigModels(data) = rx.recv_timeout(WAIT).unwrap() {
                assert_eq!(data["archive_done"], true);
                break;
            }
        }
        drop(cmd_tx);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_batch_archive_preserves_all_host_results_and_totals() {
        let (listener, http) = loopback();
        http.host_router.setSessionHost("remote", "host/1");
        let server = std::thread::spawn(move || {
            for (path, ids, results) in [
                ("/api/v1/sessions:archive", json!(["local"]), json!([{ "id": "local", "ok": true }])),
                ("/api/v1/hosts/host%2F1/proxy/api/v1/sessions:archive", json!(["remote"]), json!([{ "id": "remote", "ok": false, "error": { "code": 40401, "message": "missing" } }])),
            ] {
                let (stream, headers, body) = request(&listener);
                assert_eq!(headers.split_whitespace().nth(1), Some(path));
                assert_eq!(body["ids"], ids);
                respond(stream, json!({ "code": 0, "data": { "results": results, "succeeded": 999, "failed": 999 } }));
            }
        });
        let data = archive_sessions(&http, &["local".into(), "remote".into()]).unwrap();
        assert_eq!(data["succeeded"], 1);
        assert_eq!(data["failed"], 1);
        assert_eq!(data["results"].as_array().unwrap().len(), 2);
        assert_eq!(data["results"][1]["error"]["code"], 40401);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_attachment_upload_production_path_keeps_origin_host_and_rejects_late_draft() {
        let scratch = Scratch::new();
        let path = scratch.0.join("attachment.txt");
        std::fs::write(&path, b"owned attachment bytes").unwrap();
        let (listener, http) = loopback();
        http.host_router.setSessionHost("origin", "host/1");
        let origin = AttachmentOrigin { session_id: Some("origin".into()), workspace_root: "/project".into(), host_id: Some("host/1".into()), channel: "main".into(), generation: 7 };
        let expected = origin.clone();
        let server = std::thread::spawn(move || {
            initialize_dispatcher(&listener);
            let (stream, headers, bytes) = raw_request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host%2F1/proxy/api/v1/files HTTP/1.1\r\n"));
            assert!(headers.contains("Authorization: Bearer test-token\r\n"));
            assert!(headers.to_lowercase().contains("content-type: multipart/form-data;"));
            assert!(String::from_utf8_lossy(&bytes).contains("owned attachment bytes"));
            respond(stream, json!({ "code": 0, "data": { "id": "file/1", "name": "attachment.txt", "media_type": "text/plain", "size": 22 } }));
        });
        let (cmd_tx, cmd_rx) = std::sync::mpsc::channel();
        let (tx, rx) = std::sync::mpsc::channel();
        let dispatcher = std::thread::spawn(move || backend_thread_connected(cmd_rx, tx, http, None));
        cmd_tx.send(UiCmd::UploadFile(path.to_string_lossy().to_string(), origin)).unwrap();
        loop {
            if let BackendMsg::Uploaded(origin, file) = rx.recv_timeout(WAIT).unwrap() {
                assert!(expected.accepts(&origin));
                assert_eq!(file.origin.host_id.as_deref(), Some("host/1"));
                let mut switched = expected.clone();
                switched.session_id = Some("other".into());
                assert!(!switched.accepts(&origin));
                switched = expected.clone();
                switched.generation += 1;
                assert!(!switched.accepts(&origin));
                break;
            }
        }
        drop(cmd_tx);
        dispatcher.join().unwrap();
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_attachment_submission_and_preview_require_the_same_owner() {
        let (_listener, http) = loopback();
        http.host_router.setSessionHost("origin", "host/1");
        http.host_router.setSessionHost("other", "host/2");
        let origin = AttachmentOrigin { session_id: Some("origin".into()), host_id: Some("host/1".into()), channel: "main".into(), ..Default::default() };
        let file = UploadedFile { origin: origin.clone(), id: "file/1".into(), name: "file".into(), media_type: "image/png".into(), size: 1 };
        assert!(validate_command_attachments(&http, &UiCmd::SendPrompt("origin".into(), "text".into(), vec![file.clone()], vec![], false, false)).is_ok());
        assert!(validate_command_attachments(&http, &UiCmd::SideChatSend("other".into(), "side".into(), "text".into(), vec![file.clone()], vec![], String::new(), String::new(), String::new(), false, false)).is_err());
        assert!(validate_command_attachments(&http, &UiCmd::FlushLocalQueued("q".into(), "other".into(), "text".into(), vec![file], vec![], false, false)).is_err());
        assert_eq!(attachment_media_path(&http, &origin, "file/1").unwrap(), "/api/v1/hosts/host%2F1/proxy/api/v1/files/file%2F1");
        assert_eq!(attachment_media_path(&http, &origin, "s:image/1").unwrap(), "/api/v1/hosts/host%2F1/proxy/api/v1/sessions/origin/media/image%2F1");
        let mut different = origin.clone();
        different.host_id = Some("host/2".into());
        assert!(attachment_media_path(&http, &different, "file/1").is_err());
        assert_ne!(origin.media_key("file/1"), different.media_key("file/1"));
        http.host_router.setSessionHost("origin", "host/2");
        assert!(attachment_media_path(&http, &origin, "file/1").is_err());
    }

    #[core::prelude::v1::test]
    fn backend_new_session_attachments_keep_the_captured_workspace_owner() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/workspaces?hosts=include HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "items": [{ "id": "local", "root": "/project", "kind": "managed" }, { "id": "remote", "root": "/project", "kind": "managed", "host_id": "host/1" }] } }));
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host%2F1/proxy/api/v1/sessions HTTP/1.1\r\n"));
            assert_eq!(body["workspace_id"], "remote");
            respond(stream, json!({ "code": 0, "data": { "id": "created", "workspace_id": "remote" } }));
        });
        let file = UploadedFile { origin: AttachmentOrigin { workspace_root: "/project".into(), host_id: Some("host/1".into()), ..Default::default() }, id: "file".into(), name: "file".into(), media_type: "text/plain".into(), size: 1 };
        let session = create_session_for_attachments(&http, &[file.clone()], false, None).unwrap();
        assert_eq!(session, "created");
        assert!(validate_attachment_owners(&http, &session, &[file]).is_ok());
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_attachment_local_origin_cannot_silently_become_remote() {
        let (listener, http) = loopback();
        http.host_router.setSessionHost("origin", "host/1");
        let local = AttachmentOrigin { session_id: Some("origin".into()), channel: "main".into(), ..Default::default() };
        let mut remote = local.clone();
        remote.host_id = Some("host/1".into());
        assert!(!local.accepts(&remote));
        assert!(!remote.accepts(&local));
        assert_ne!(local.scope_key(), remote.scope_key());
        assert!(upload_file(&http, "missing-fixture", &local).unwrap_err().contains("owner changed"));
        assert!(attachment_media_path(&http, &local, "file").is_err());
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        http.host_router.applyHostRecords(&[("host/1".into(), "disconnected".into())]);
        assert!(resolve_attachment_origin(&http, &remote).unwrap_err().contains("not ready"));
    }

    #[core::prelude::v1::test]
    fn backend_attachment_draft_results_reject_every_origin_boundary() {
        let origin = AttachmentOrigin { session_id: Some("session".into()), workspace_root: "/project".into(), host_id: Some("host".into()), channel: "main:main".into(), generation: 4 };
        assert!(origin.accepts(&origin));
        for changed in [
            AttachmentOrigin { session_id: Some("next".into()), ..origin.clone() },
            AttachmentOrigin { workspace_root: "/next".into(), ..origin.clone() },
            AttachmentOrigin { host_id: None, ..origin.clone() },
            AttachmentOrigin { channel: "side:main".into(), ..origin.clone() },
            AttachmentOrigin { generation: 5, ..origin.clone() },
        ] {
            assert!(!changed.accepts(&origin));
            assert!(!origin.accepts(&changed));
        }
    }

    #[core::prelude::v1::test]
    fn backend_new_session_local_attachment_lookup_ignores_same_root_on_remote() {
        let (listener, http) = loopback();
        let server = std::thread::spawn(move || {
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("GET /api/v1/workspaces?hosts=include HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "items": [
                { "id": "remote", "root": "/project", "kind": "managed", "host_id": "host" },
                { "id": "local", "root": "/project", "kind": "managed" }
            ] } }));
            let (stream, headers, _) = raw_request(&listener);
            assert!(headers.starts_with("POST /api/v1/files HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 0, "data": { "id": "local-file" } }));
        });
        let scratch = Scratch::new();
        let path = scratch.0.join("local.txt");
        std::fs::write(&path, b"local").unwrap();
        let origin = AttachmentOrigin { workspace_root: "/project".into(), channel: "main:main".into(), generation: 2, ..Default::default() };
        let uploaded = upload_file(&http, &path.to_string_lossy(), &origin).unwrap();
        assert_eq!(uploaded.origin, origin);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_new_session_attachment_lookup_failure_prevents_upload_and_creation() {
        for create in [false, true] {
            let (listener, http) = loopback();
            let server = std::thread::spawn(move || {
                let (stream, headers, _) = request(&listener);
                assert!(headers.starts_with("GET /api/v1/workspaces?hosts=include HTTP/1.1\r\n"));
                respond(stream, json!({ "code": 50001, "msg": "fixture workspace failure" }));
            });
            let origin = AttachmentOrigin { workspace_root: "/project".into(), ..Default::default() };
            let error = if create {
                let file = UploadedFile { origin, id: "file".into(), name: "file".into(), media_type: "text/plain".into(), size: 1 };
                create_session_for_attachments(&http, &[file], false, None).unwrap_err()
            } else {
                upload_file(&http, "missing-fixture", &origin).unwrap_err()
            };
            assert!(error.contains("fixture workspace failure"));
            server.join().unwrap();
        }
    }

    #[core::prelude::v1::test]
    fn backend_batch_archive_keeps_other_hosts_after_a_host_failure() {
        let (listener, http) = loopback();
        http.host_router.setSessionHost("remote", "host");
        let server = std::thread::spawn(move || {
            let (stream, headers, _) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/sessions:archive HTTP/1.1\r\n"));
            respond(stream, json!({ "code": 50001, "msg": "fixture archive failure" }));
            let (stream, headers, body) = request(&listener);
            assert!(headers.starts_with("POST /api/v1/hosts/host/proxy/api/v1/sessions:archive HTTP/1.1\r\n"));
            assert_eq!(body["ids"], json!(["remote"]));
            respond(stream, json!({ "code": 0, "data": { "results": [{ "id": "remote", "ok": true }] } }));
        });
        let data = archive_sessions(&http, &["local".into(), "remote".into()]).unwrap();
        assert_eq!(data["succeeded"], 1);
        assert_eq!(data["failed"], 1);
        assert_eq!(data["results"][0]["id"], "local");
        assert!(data["results"][0]["error"]["message"].as_str().unwrap().contains("fixture archive failure"));
        assert_eq!(data["results"][1]["ok"], true);
        server.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn backend_shutdown_deadline_is_shared_across_repeated_cleanup() {
        let control = BackendRunControl::default();
        let deadline = control.shutdown_deadline();
        control.begin_owned_shutdown();
        control.finish_owned_shutdown();
        assert_eq!(control.shutdown_deadline(), deadline);
        assert!(!control.child_stop_started.load(Ordering::SeqCst));
        assert!(control.readers.lock().unwrap().is_empty());
    }

    #[core::prelude::v1::test]
    fn backend_early_scope_exit_stops_its_registered_child() {
        let scratch = Scratch::new();
        let mut owned = owned_child("graceful", &scratch.0);
        let child = Arc::new(std::sync::Mutex::new(owned.child.take().unwrap()));
        let control = Arc::new(BackendRunControl::default());
        *control.child.lock().unwrap() = Some(child.clone());
        {
            let _shutdown = BackendThreadGuard(control.clone());
        }
        assert!(child.lock().unwrap().try_wait().unwrap().is_some());
        assert!(control.failure.lock().unwrap().is_none());
        assert!(control.requests.is_cancelled());
    }

    #[core::prelude::v1::test]
    fn backend_picker_shutdown_cleans_its_owned_child_and_stdout_reader() {
        let scratch = Scratch::new();
        let control = BackendRunControl::default();
        control.stopping.store(true, Ordering::SeqCst);
        let error = run_owned_picker(owned_child_command("ignore", &scratch.0), &control).unwrap_err();
        assert_eq!(error, "file picker cancelled during shutdown");
        control.finish_owned_shutdown();
        assert!(control.readers.lock().unwrap().is_empty());
        assert!(control.failure.lock().unwrap().is_none());
    }

    #[core::prelude::v1::test]
    fn backend_startup_cancellation_reaps_child_and_ready_reader() {
        let scratch = Scratch::new();
        let cwd = scratch.0.clone();
        let (result_tx, result_rx) = std::sync::mpsc::channel();
        let handle = backend_process_handle(move |control| {
            let mut child = owned_child_command("graceful", &cwd).spawn().unwrap();
            let result = spawn_backend_finish_controlled(&mut child, "fixture-token".into(), Some(&control));
            let cleanup = stop_backend_child_until(&mut child, control.shutdown_deadline());
            let reaped = child.try_wait().unwrap().is_some();
            result_tx.send((result.err(), cleanup, reaped)).unwrap();
        });
        let started = std::time::Instant::now();
        while handle.control.readers.lock().unwrap().is_empty() {
            assert!(started.elapsed() < WAIT);
            std::thread::yield_now();
        }
        handle.close().unwrap();
        handle.close().unwrap();
        let (error, cleanup, reaped) = result_rx.recv_timeout(WAIT).unwrap();
        assert_eq!(error.as_deref(), Some("backend startup cancelled"));
        assert!(cleanup.is_ok());
        assert!(reaped);
        assert!(handle.control.readers.lock().unwrap().is_empty());
    }
}
