use super::pr_preview_native::{self, VerifiedNativePreview};
use super::pr_preview_state::{build_rollback_notice, read_persisted_pr_preview_state, write_persisted_pr_preview_state};
use crate::app::single_instance::{acquire_single_instance_lock, forward_to_primary, instance_inbox, InstanceInbox, InstanceLaunch, InstanceScope, InstanceStartup};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const CHILD_SESSION_ENV: &str = "KIMI_DESKTOP_NATIVE_SESSION";
const BOOT_TIMEOUT: Duration = Duration::from_secs(90);
const CONTROL_TIMEOUT: Duration = Duration::from_millis(750);
const MAX_CONTROL_FRAME: usize = 256 * 1024;
static CHILD_SESSION: OnceLock<Value> = OnceLock::new();
static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);
static READY_SENT: AtomicBool = AtomicBool::new(false);
static SUPERVISOR_STOP: AtomicBool = AtomicBool::new(false);

pub fn channel(version: &str, packaged: bool) -> &'static str {
    if super::release_channel::is_dev_canary_override(packaged) { "dev-canary" }
    else { super::release_channel::release_channel_name(version, packaged) }
}

pub fn child_session() -> Option<&'static Value> { CHILD_SESSION.get() }
pub fn host_identity() -> (String, bool) {
    let session = child_session();
    (session.and_then(|value| value["hostVersion"].as_str()).unwrap_or(crate::app::identity::native_desktop_version()).into(),
     session.and_then(|value| value["hostPackaged"].as_bool()).unwrap_or(!cfg!(debug_assertions)))
}
pub fn shutdown_requested() -> bool { SHUTDOWN_REQUESTED.load(Ordering::Acquire) }

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value.get(key).and_then(Value::as_str).filter(|value| !value.is_empty()).ok_or_else(|| format!("Missing native launcher field: {key}"))
}

fn write_control(stream: &mut TcpStream, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    if bytes.is_empty() || bytes.len() > MAX_CONTROL_FRAME { return Err("Native launcher frame exceeds limit".into()); }
    stream.set_write_timeout(Some(CONTROL_TIMEOUT)).map_err(|error| error.to_string())?;
    stream.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| stream.write_all(&bytes)).map_err(|error| error.to_string())
}

fn read_control(stream: &mut TcpStream) -> Result<Value, String> { read_control_with_timeout(stream, CONTROL_TIMEOUT) }

fn read_control_with_timeout(stream: &mut TcpStream, timeout: Duration) -> Result<Value, String> {
    stream.set_read_timeout(Some(timeout)).map_err(|error| error.to_string())?;
    let mut header = [0; 4];
    stream.read_exact(&mut header).map_err(|error| error.to_string())?;
    let size = u32::from_le_bytes(header) as usize;
    if size == 0 || size > MAX_CONTROL_FRAME { return Err("Invalid native launcher frame length".into()); }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn child_request(kind: &str) -> Result<(), String> { child_request_args(kind, None) }

fn child_request_args(kind: &str, args: Option<&[String]>) -> Result<(), String> {
    let session = child_session().ok_or("The native preview launcher is unavailable; restart the desktop application")?;
    let address: SocketAddr = field(session, "address")?.parse().map_err(|_| "Invalid native launcher address")?;
    if !address.ip().is_loopback() { return Err("Native launcher must use loopback".into()); }
    let mut stream = TcpStream::connect_timeout(&address, CONTROL_TIMEOUT).map_err(|error| error.to_string())?;
    write_control(&mut stream, &json!({"protocol":1, "kind":kind, "token":field(session, "token")?, "pid":std::process::id(), "args":args}))?;
    if read_control(&mut stream)?.get("ok").and_then(Value::as_bool) != Some(true) { return Err("Native launcher rejected the request".into()); }
    Ok(())
}

pub fn request_open_in(app_id: &str, path: &str) -> Result<(), String> {
    open_in_arguments(&json!({"args":[app_id,path]}))?;
    request_shell("open-in", &[app_id, path])
}

pub fn request_open_external(url: &str) -> Result<(), String> {
    crate::shell::external_links::validate_external_url(url)?;
    request_shell("open-external", &[url])
}

fn request_shell(kind: &str, args: &[&str]) -> Result<(), String> {
    let session = child_session().ok_or("The original desktop shell host is unavailable")?;
    let address: SocketAddr = field(session, "address")?.parse().map_err(|_| "Invalid native launcher address")?;
    if !address.ip().is_loopback() { return Err("Native launcher must use loopback".into()); }
    let mut stream = TcpStream::connect_timeout(&address, CONTROL_TIMEOUT).map_err(|error| error.to_string())?;
    write_control(&mut stream, &json!({"protocol":1,"kind":kind,"token":field(session,"token")?,"pid":std::process::id(),"args":args}))?;
    let response = read_control_with_timeout(&mut stream, Duration::from_secs(30))?;
    if response["ok"].as_bool() == Some(true) { Ok(()) } else { Err(response["error"].as_str().unwrap_or("The original host could not open the target").into()) }
}

fn external_arguments(value: &Value) -> Result<Vec<std::ffi::OsString>, String> {
    let args = value["args"].as_array().filter(|args| args.len() == 1).ok_or("Invalid native external-link request")?;
    let url = args[0].as_str().ok_or("Invalid native external URL")?;
    crate::shell::external_links::validate_external_url(url)?;
    Ok(vec![url.into()])
}

fn open_in_arguments(value: &Value) -> Result<Vec<std::ffi::OsString>, String> {
    let args = value["args"].as_array().filter(|args| args.len() == 2).ok_or("Invalid native open-in request")?;
    let id = args[0].as_str().filter(|id| id.len() <= 64 && !id.contains('\0')).ok_or("Invalid native open-in application")?;
    if !["system", "file-manager"].contains(&id) && crate::system::open_in::OpenInAppId::parse(id).is_none() { return Err("Unknown native open-in application".into()); }
    let path = args[1].as_str().filter(|path| path.len() <= 131_072).ok_or("Invalid native open-in path")?;
    if !crate::ipc::handlers::systemTerminalIpc::valid_open_in_arguments(Some(id), Some(path)) { return Err("Invalid native open-in path".into()); }
    Ok(vec![id.into(), path.into()])
}

struct ShellTasks(Vec<std::thread::JoinHandle<()>>);
impl ShellTasks {
    fn dispatch(&mut self, stream: &TcpStream, kind: &str, args: &[std::ffi::OsString]) -> Result<(), String> {
        let external = kind == "open-external";
        if !matches!(kind, "open-in" | "open-external") || args.len() != if external { 1 } else { 2 } { return Err("Invalid native shell request".into()); }
        let mut pending = Vec::new();
        for thread in self.0.drain(..) {
            if thread.is_finished() { if thread.join().is_err() { eprintln!("Native shell host worker panicked"); } }
            else { pending.push(thread); }
        }
        self.0 = pending;
        if self.0.len() >= 8 { return Err("The original desktop shell host is busy".into()); }
        let mut stream = stream.try_clone().map_err(|error| error.to_string())?;
        let args = args.to_vec();
        self.0.push(std::thread::Builder::new().name("native-shell-open".into()).spawn(move || {
            let result = if external {
                match crate::shell::external_links::open_external_url_unsupervised(&args[0].to_string_lossy()) {
                    Ok(()) => json!({"ok":true}), Err(error) => json!({"ok":false,"error":error}),
                }
            } else { crate::system::open_in::open_in_app_unsupervised(&args[0].to_string_lossy(), &args[1].to_string_lossy()).to_json() };
            let _ = write_control(&mut stream, &result);
        }).map_err(|error| error.to_string())?);
        Ok(())
    }
}
impl Drop for ShellTasks {
    fn drop(&mut self) { for thread in self.0.drain(..) { if thread.join().is_err() { eprintln!("Native shell host worker panicked during shutdown"); } } }
}

pub fn request_restart() -> Result<(), String> {
    child_request("restart")?;
    SHUTDOWN_REQUESTED.store(true, Ordering::Release);
    Ok(())
}

pub fn request_install_update(request: &super::native_update_installer::NativeUpdateInstall) -> Result<(), String> {
    child_request_args("install-update", Some(&request.arguments()))?;
    SHUTDOWN_REQUESTED.store(true, Ordering::Release);
    Ok(())
}

pub fn request_environment_restart(args: &[String]) -> Result<(), String> {
    child_request_args("restart-environment", Some(args))?;
    SHUTDOWN_REQUESTED.store(true, Ordering::Release);
    Ok(())
}

pub fn mark_native_ready() -> Result<(), String> {
    if child_session().is_none() || READY_SENT.load(Ordering::Acquire) { return Ok(()); }
    child_request("ready")?;
    READY_SENT.store(true, Ordering::Release);
    Ok(())
}

pub fn initialize_child_session() -> Result<bool, String> {
    let Some(raw) = std::env::var_os(CHILD_SESSION_ENV) else { return Ok(false); };
    std::env::remove_var(CHILD_SESSION_ENV);
    let raw = raw.into_string().map_err(|_| "Invalid native launcher session encoding")?;
    if raw.len() > MAX_CONTROL_FRAME { return Err("Native launcher session exceeds limit".into()); }
    let session: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    if session.get("protocol").and_then(Value::as_u64) != Some(1)
        || !pr_preview_native::valid_hex(field(&session, "token")?, 64)
        || session["hostPackaged"].as_bool().is_none()
        || field(&session, "hostVersion")?.len() > 256
        || !Path::new(field(&session, "hostExecutable")?).is_absolute() { return Err("Invalid native launcher session".into()); }
    let current = std::env::current_exe().and_then(|path| path.canonicalize()).map_err(|error| error.to_string())?;
    let expected = Path::new(field(&session, "executable")?).canonicalize().map_err(|error| error.to_string())?;
    if current != expected || pr_preview_native::sha256_file(&current)? != field(&session, "executableSha256")? { return Err("Native launcher executable identity mismatch".into()); }
    if let Some(bundle) = pr_preview_native::selected_native_bundle(field(&session, "userDataDir")?)? {
        if bundle.frontend != current { return Err("Selected GPUI preview differs from the launched frontend".into()); }
        let persisted = read_persisted_pr_preview_state(field(&session, "userDataDir")?);
        let active = crate::apps::desktop::src::shared::pr_preview::as_pr_preview_active_info(&persisted["active"]).ok_or("Native preview active state is invalid")?;
        let host_executable = field(&session, "hostExecutable")?.to_string();
        let host_resources = Path::new(&host_executable).parent().ok_or("Invalid original host path")?.to_string_lossy().into_owned();
        super::pr_preview_runtime::set_pr_preview_runtime_context(Some(super::pr_preview_runtime::PrPreviewRuntimeContext {
            bootstrapped: true, host_version: field(&session, "hostVersion")?.into(), host_app_path: host_executable,
            host_resources_path: host_resources, host_compat: super::pr_preview::empty_host_compat(),
            bundle_dir: bundle.root.to_string_lossy().into_owned(), native_dir: Some(bundle.root.join("native").to_string_lossy().into_owned()),
            backend_executable: bundle.backend.to_string_lossy().into_owned(), active,
            request_exit: Some(std::sync::Arc::new(|| { request_restart()?; Ok(json!({"status":"relaunching"})) })),
        }));
        std::env::set_var("KIMI_DESKTOP_WEB_ASSETS", &bundle.web_assets);
    } else if current != Path::new(field(&session, "hostExecutable")?).canonicalize().map_err(|error| error.to_string())? {
        return Err("An unselected preview cannot impersonate the original host".into());
    }
    #[cfg(unix)]
    super::pr_preview_processes::protect_current_group()?;
    CHILD_SESSION.set(session).map_err(|_| "Native launcher child session was initialized twice")?;
    child_request("hello")?;
    if let Some(applied) = child_session().and_then(|session| session.get("appliedRuntimeEnvironment")) {
        crate::app::runtime_environment::inherit_native_applied_runtime_environment(applied)?;
    }
    Ok(true)
}

pub fn persist_native_rollback(user_data: &str, reason: &str, detail: &str) -> Result<(), String> {
    let previous = read_persisted_pr_preview_state(user_data);
    let now = crate::packages::app_client::src::client::useSessionAdmin::iso_of_ms(
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|time| time.as_millis() as i64).unwrap_or(0));
    let notice = build_rollback_notice(&previous["active"], reason, Some(detail), &now);
    write_persisted_pr_preview_state(user_data, &json!({"schemaVersion":1, "active":null, "bootFailures":0, "lastBootError":detail, "lastRollback":notice}))
}

fn control_kind(value: &Value, token: &str, pid: u32) -> Result<String, String> {
    if value.get("protocol").and_then(Value::as_u64) != Some(1)
        || value.get("token").and_then(Value::as_str) != Some(token)
        || value.get("pid").and_then(Value::as_u64) != Some(pid as u64) { return Err("Native launcher authentication failed".into()); }
    let kind = field(value, "kind")?;
    if !["hello", "ready", "restart", "restart-environment", "install-update", "open-in", "open-external"].contains(&kind) { return Err("Unsupported native launcher request".into()); }
    Ok(kind.into())
}

fn random_token() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(windows)]
pub(crate) struct ChildTree(windows::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl ChildTree {
    pub(crate) fn attach(child: &Child) -> Result<Self, String> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::JobObjects::*;
        let handle = unsafe { CreateJobObjectW(None, windows::core::PCWSTR::null()) }.map_err(|error| error.to_string())?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let result = unsafe { SetInformationJobObject(handle, JobObjectExtendedLimitInformation, &limits as *const _ as *const _, std::mem::size_of_val(&limits) as u32)
            .and_then(|_| AssignProcessToJobObject(handle, HANDLE(child.as_raw_handle()))) };
        if let Err(error) = result { unsafe { let _ = CloseHandle(handle); } return Err(error.to_string()); }
        Ok(Self(handle))
    }
}
#[cfg(windows)]
impl Drop for ChildTree { fn drop(&mut self) { unsafe { let _ = windows::Win32::Foundation::CloseHandle(self.0); } } }
#[cfg(unix)]
pub(crate) struct ChildTree(i32);
#[cfg(unix)]
impl ChildTree {
    pub(crate) fn attach(child: &Child) -> Result<Self, String> {
        let group = i32::try_from(child.id()).map_err(|error| error.to_string())?;
        if group <= 1 { return Err("Invalid native frontend process group".into()); }
        Ok(Self(group))
    }
}
#[cfg(unix)]
impl Drop for ChildTree {
    fn drop(&mut self) {
        extern "C" { fn kill(pid: i32, signal: i32) -> i32; }
        // Each frontend starts a new process group with its own PID before exec.
        if unsafe { kill(-self.0, 9) } != 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(3) { crate::diagnostics::log::warn(&format!("[pr-preview] native process-group cleanup failed: {error}")); }
        }
    }
}

fn spawn_frontend(executable: &Path, args: &[std::ffi::OsString], session: &Value, cwd: &Path, owner: &super::pr_preview_processes::NativeProcessOwner) -> Result<(Child, ChildTree), String> {
    let mut command = Command::new(executable);
    command.args(args).current_dir(cwd).env(CHILD_SESSION_ENV, session.to_string());
    if let Some(environment) = &owner.environment { command.env(super::pr_preview_processes::OWNER_ENV, environment); }
    #[cfg(unix)]
    { use std::os::unix::process::CommandExt; command.process_group(0); }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    match ChildTree::attach(&child) {
        Ok(tree) => Ok((child, tree)),
        Err(error) => { let _ = child.kill(); let _ = child.wait(); Err(format!("Failed to contain the native frontend process tree: {error}")) }
    }
}

struct LauncherHost {
    executable: PathBuf,
    sha256: String,
    version: String,
    packaged: bool,
    channel: String,
    home: PathBuf,
    runtime_path: PathBuf,
    user_data: String,
    cwd: PathBuf,
    args: Vec<std::ffi::OsString>,
    boot_timeout: Duration,
    restart_timeout: Duration,
}

pub fn supervise_native_desktop() -> Result<ExitCode, String> {
    #[cfg(target_os = "macos")]
    { return run_launcher_event_loop(supervise_native_desktop_inner); }
    #[cfg(not(target_os = "macos"))]
    supervise_native_desktop_inner()
}

fn supervise_native_desktop_inner() -> Result<ExitCode, String> {
    let version = crate::app::identity::native_desktop_version();
    let packaged = !cfg!(debug_assertions);
    let home = crate::home::kimi_home();
    let channel = channel(version, packaged);
    let argv = std::env::args_os().map(|arg| arg.into_string().map_err(|_| "Desktop arguments must be Unicode".to_string())).collect::<Result<Vec<_>, _>>()?;
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    let startup = InstanceLaunch::new(argv, cwd.clone()).map_err(|error| error.to_string())?;
    let mut instance = match acquire_single_instance_lock(InstanceScope::new(&home, channel).map_err(|error| error.to_string())?, startup, instance_inbox().clone()).map_err(|error| error.to_string())? {
        InstanceStartup::Forwarded => return Ok(ExitCode::SUCCESS),
        InstanceStartup::Primary(guard) => guard,
    };
    if let Err(error) = crate::app::native_protocol::register() { eprintln!("Desktop protocol registration failed: {error}"); }
    let executable = std::env::current_exe().and_then(|path| path.canonicalize()).map_err(|error| error.to_string())?;
    let sha256 = pr_preview_native::sha256_file(&executable)?;
    let user_data = super::pr_preview::native_pr_preview_user_data_dir(&home, version, packaged).to_string_lossy().into_owned();
    super::pr_preview_boot::initialize_native_pr_preview()?;
    let mut host = LauncherHost { executable, sha256, version:version.into(), packaged, channel:channel.into(), home, runtime_path:crate::app::runtime_environment::runtime_environment_path(), user_data, cwd,
        args:std::env::args_os().skip(1).collect(), boot_timeout:BOOT_TIMEOUT, restart_timeout:Duration::from_secs(20) };
    let mut installer = None;
    let result = (|| loop {
        let ui_scope = InstanceScope::new(&host.home, &format!("{}-ui", host.channel)).map_err(|error| error.to_string())?;
        match run_native_frontend(&host, instance_inbox(), &ui_scope)? {
            FrontendOutcome::Exit(code) => break Ok(code),
            FrontendOutcome::Install(request) => { installer = Some(request); break Ok(ExitCode::SUCCESS); },
            FrontendOutcome::RestartEnvironment(args) => {
                instance.release_for_relaunch().map_err(|error| error.to_string())?;
                refresh_launcher_environment(&mut host);
                host.args = args;
                let scope = InstanceScope::new(&host.home, &host.channel).map_err(|error| error.to_string())?;
                let startup = InstanceLaunch::new(Vec::new(), host.cwd.clone()).map_err(|error| error.to_string())?;
                match acquire_single_instance_lock(scope.clone(), startup, instance_inbox().clone()).map_err(|error| error.to_string())? {
                    InstanceStartup::Primary(guard) => instance = guard,
                    InstanceStartup::Forwarded => {
                        while let Some(request) = instance_inbox().lock().map_err(|_| "Native launch queue poisoned")?.pop() { forward_to_primary(&scope, &request).map_err(|error| error.to_string())?; }
                        break Ok(ExitCode::SUCCESS);
                    }
                }
                super::pr_preview_boot::initialize_native_pr_preview()?;
            }
        }
    })();
    if let Err(error) = instance.shutdown() {
        let error = format!("Native supervisor single-instance shutdown failed: {error}");
        if installer.is_some() { super::native_update_installer::record_failure_at(&host.home, &error); }
        return Err(error);
    }
    if let Some(installer) = installer {
        crate::app::runtime_environment::restore_inherited_runtime_env();
        if let Err(error) = installer.launch(&host.executable, &host.home) {
            super::native_update_installer::record_failure_at(&host.home, &error);
            let mut relaunch = Command::new(&host.executable); relaunch.args(&host.args);
            if let Err(error) = relaunch.spawn() { super::updater::update_log(&format!("Could not reopen native host after update failure: {error}")); }
            return Err(error);
        }
    }
    result
}

#[cfg(target_os = "macos")]
pub fn install_native_url_handlers(application: &gpui_kit::Application) {
    application.on_open_urls(|urls| {
        if let Err(error) = crate::app::lifecycle::enqueue_native_open_urls(urls) { crate::diagnostics::log::warn(&format!("[native-url-open] {error}")); }
    });
    application.on_reopen(|_| {
        if let Err(error) = crate::app::lifecycle::enqueue_native_reopen() { crate::diagnostics::log::warn(&format!("[native-reopen] {error}")); }
    });
}

#[cfg(target_os = "macos")]
fn run_launcher_event_loop(worker: impl FnOnce() -> Result<ExitCode, String> + Send + 'static) -> Result<ExitCode, String> {
    use gpui_kit::*;
    let result = std::sync::Arc::new(std::sync::Mutex::new(None));
    let outcome = result.clone();
    let thread = std::thread::Builder::new().name("native-desktop-supervisor".into()).spawn(move || {
        let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(worker)).unwrap_or_else(|_| Err("Native desktop supervisor panicked".into()));
        *outcome.lock().unwrap_or_else(|poison| poison.into_inner()) = Some(value);
    }).map_err(|error| error.to_string())?;
    let application = gpui_kit::application();
    install_native_url_handlers(&application);
    let completed = result.clone();
    application.run(move |cx| {
        cx.spawn(async move |cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(Duration::from_millis(20)).await;
                if completed.lock().unwrap_or_else(|poison| poison.into_inner()).is_some() {
                    let _ = cx.update(|cx| cx.quit());
                    break;
                }
            }
        }).detach();
    });
    SUPERVISOR_STOP.store(true, Ordering::Release);
    thread.join().map_err(|_| "Native desktop supervisor thread failed")?;
    let value = result.lock().map_err(|_| "Native desktop supervisor result poisoned")?.take().ok_or("Native desktop supervisor stopped without a result")?;
    value
}

#[derive(Debug, PartialEq)]
enum FrontendOutcome { Exit(ExitCode), RestartEnvironment(Vec<std::ffi::OsString>), Install(super::native_update_installer::NativeUpdateInstall) }

fn refresh_launcher_environment(host: &mut LauncherHost) {
    crate::app::runtime_environment::restore_inherited_runtime_env();
    crate::app::runtime_environment::apply_runtime_environment_overrides_from_path(&host.runtime_path);
    if let Err(error) = crate::system::shell_env::resolve_shell_env() { eprintln!("Desktop relaunch shell environment import failed: {error}"); }
    host.home = crate::home::kimi_home();
    host.channel = channel(&host.version, host.packaged).into();
    host.user_data = super::pr_preview::native_pr_preview_user_data_dir(&host.home, &host.version, host.packaged).to_string_lossy().into_owned();
}

fn restart_arguments(value: &Value) -> Result<Vec<std::ffi::OsString>, String> {
    value["args"].as_array().filter(|args| args.len() <= 128).ok_or("Invalid native restart argument list")?.iter().map(|arg| {
        arg.as_str().filter(|arg| arg.len() <= 4096 && !arg.contains('\0')).map(std::ffi::OsString::from).ok_or("Invalid native restart argument".to_string())
    }).collect()
}

fn run_native_frontend(host: &LauncherHost, inbox: &std::sync::Arc<std::sync::Mutex<InstanceInbox>>, ui_scope: &InstanceScope) -> Result<FrontendOutcome, String> {
    let user_data = &host.user_data;
    loop {
        let bundle = match pr_preview_native::selected_native_bundle(&user_data) {
            Ok(bundle) => bundle,
            Err(error) => { persist_native_rollback(&user_data, "incompatible-host", &error)?; None }
        };
        let executable = bundle.as_ref().map(|bundle| bundle.frontend.as_path()).unwrap_or(&host.executable);
        let expected_hash = match &bundle {
            Some(bundle) => bundle.manifest.files.iter().find(|file| file.path == bundle.manifest.frontend).ok_or("Missing native frontend hash")?.sha256.clone(),
            None => host.sha256.clone(),
        };
        let identity = pr_preview_native::sha256_file(executable).and_then(|actual| {
            if actual == expected_hash { Ok(()) } else { Err("Native frontend identity changed before launch".to_string()) }
        });
        if let Err(error) = identity {
            if bundle.is_some() { persist_native_rollback(user_data, "incompatible-host", &error)?; continue; }
            return Err(format!("The original host cannot be verified: {error}"));
        }
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|error| error.to_string())?;
        listener.set_nonblocking(true).map_err(|error| error.to_string())?;
        let token = random_token()?;
        let session = json!({"protocol":1, "address":listener.local_addr().map_err(|error| error.to_string())?.to_string(), "token":token,
            "hostExecutable":host.executable, "hostVersion":host.version, "hostPackaged":host.packaged, "channel":host.channel, "homeDir":host.home, "userDataDir":user_data, "runtimeEnvironmentPath":host.runtime_path, "workingDirectory":host.cwd,
            "executable":executable, "executableSha256":expected_hash, "appliedRuntimeEnvironment":crate::app::runtime_environment::native_applied_runtime_environment()});
        if bundle.is_some() {
            let mut state = read_persisted_pr_preview_state(&user_data);
            state["bootFailures"] = json!(state["bootFailures"].as_u64().unwrap_or(0) + 1);
            write_persisted_pr_preview_state(&user_data, &state)?;
        }
        let mut process_owner = super::pr_preview_processes::NativeProcessOwner::start(&host.executable)?;
        let (mut child, tree) = match spawn_frontend(executable, &host.args, &session, &host.cwd, &process_owner) {
            Ok(child) => child,
            Err(error) if bundle.is_some() => { persist_native_rollback(&user_data, "boot-error", &error)?; continue; }
            Err(error) => return Err(error),
        };
        let deadline = Instant::now() + host.boot_timeout;
        let mut ready = false;
        let mut restart = false;
        let mut environment_restart = None;
        let mut install_update = None;
        let mut restart_deadline = None;
        let mut timed_out = false;
        let mut shell_tasks = ShellTasks(Vec::new());
        let status = loop {
            match listener.accept() {
                Ok((mut stream, peer)) if peer.ip().is_loopback() => {
                    let request = read_control(&mut stream).and_then(|value| {
                        let kind = control_kind(&value, &token, child.id())?;
                        let args = match kind.as_str() {
                            "restart-environment" => Some(restart_arguments(&value)?),
                            "install-update" => {
                                if bundle.is_some() || !host.packaged { return Err("Native updates require the installed original host".into()); }
                                let args = restart_arguments(&value)?.into_iter().map(|value| value.into_string().map_err(|_| "Invalid native update argument encoding".to_string())).collect::<Result<Vec<_>, _>>()?;
                                Some(super::native_update_installer::NativeUpdateInstall::from_arguments(&args, &host.version)?.arguments().into_iter().map(Into::into).collect())
                            },
                            "open-in" => Some(open_in_arguments(&value)?),
                            "open-external" => Some(external_arguments(&value)?),
                            _ => None,
                        };
                        Ok((kind, args))
                    });
                    let mut response = Some(match &request { Ok(_) => json!({"ok":true}), Err(error) => json!({"ok":false,"error":error}) });
                    if let Ok((kind, args)) = &request {
                        match kind.as_str() {
                            "open-in" | "open-external" => {
                                match shell_tasks.dispatch(&stream, kind, args.as_deref().unwrap_or(&[])) {
                                    Ok(()) => response = None,
                                    Err(error) => response = Some(json!({"ok":false,"error":error})),
                                }
                            }
                            "ready" => { ready = true;
                                if bundle.is_some() { let mut state = read_persisted_pr_preview_state(&user_data); state["bootFailures"] = json!(0); write_persisted_pr_preview_state(&user_data, &state)?; }
                            }
                            "install-update" => {
                                let args = args.as_ref().into_iter().flatten().map(|value| value.to_string_lossy().into_owned()).collect::<Vec<_>>();
                                match super::native_update_installer::NativeUpdateInstall::from_arguments(&args, &host.version) {
                                    Ok(request) => { install_update = Some(request); restart_deadline.get_or_insert_with(|| Instant::now() + host.restart_timeout); },
                                    Err(error) => response = Some(json!({"ok":false,"error":error})),
                                }
                            }
                            "restart" | "restart-environment" => {
                                restart = true;
                                if environment_restart.is_none() { environment_restart = args.clone(); }
                                restart_deadline.get_or_insert_with(|| Instant::now() + host.restart_timeout);
                            },
                            _ => {}
                        }
                    }
                    if let Some(response) = response { let _ = write_control(&mut stream, &response); }
                }
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => { let _ = child.kill(); let _ = child.wait(); return Err(error.to_string()); }
            }
            if ready && !restart && install_update.is_none() {
                let pending = inbox.lock().map_err(|_| "Native launch queue poisoned")?.front().cloned();
                if let Some(request) = pending {
                    if forward_to_primary(ui_scope, &request).is_ok() { inbox.lock().map_err(|_| "Native launch queue poisoned")?.acknowledge(&request.id); }
                }
            }
            if SUPERVISOR_STOP.load(Ordering::Acquire) {
                let _ = child.kill();
                break child.wait().map_err(|error| error.to_string())?;
            }
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? { break status; }
            if (!ready && Instant::now() >= deadline) || restart_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                timed_out = true;
                let _ = child.kill();
                break child.wait().map_err(|error| error.to_string())?;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        drop(tree);
        process_owner.shutdown()?;
        drop(shell_tasks);
        if SUPERVISOR_STOP.load(Ordering::Acquire) { return Ok(FrontendOutcome::Exit(ExitCode::SUCCESS)); }
        if let Some(request) = install_update {
            if status.success() && !timed_out { return Ok(FrontendOutcome::Install(request)); }
            let error = "Native desktop did not finish shutdown before update installation";
            super::native_update_installer::record_failure_at(&host.home, error);
            return Err(error.into());
        }
        if restart && status.success() {
            if let Some(args) = environment_restart {
                return Ok(FrontendOutcome::RestartEnvironment(args));
            }
            continue;
        }
        if restart || (bundle.is_some() && (timed_out || !ready || !status.success())) {
            persist_native_rollback(user_data, if timed_out { "crash-loop" } else { "boot-error" }, &format!("GPUI preview lifecycle failed (status={status}, ready={ready}, timeout={timed_out}, restart={restart})"))?;
            continue;
        }
        return Ok(FrontendOutcome::Exit(if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE }));
    }
}

#[cfg(target_os = "macos")]
#[path = "pr-preview-url-open-probe.rs"]
mod url_open_probe;

#[cfg(target_os = "macos")]
pub fn run_url_open_probe_entry() -> Option<ExitCode> { url_open_probe::entry() }

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_launcher_rejects_foreign_process_or_token() {
        let valid = json!({"protocol":1,"kind":"ready","token":"secret","pid":42});
        assert_eq!(control_kind(&valid, "secret", 42).unwrap(), "ready");
        assert!(control_kind(&valid, "other", 42).is_err());
        assert!(control_kind(&valid, "secret", 41).is_err());
        assert!(control_kind(&json!({"protocol":1,"kind":"exec","token":"secret","pid":42}), "secret", 42).is_err());
    }
    #[core::prelude::v1::test]
    fn native_launcher_control_frames_round_trip() {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_control(&mut stream).unwrap();
            assert_eq!(control_kind(&request, "secret", 42).unwrap(), "restart");
            write_control(&mut stream, &json!({"ok":true})).unwrap();
        });
        let mut stream = TcpStream::connect(address).unwrap();
        write_control(&mut stream, &json!({"protocol":1,"kind":"restart","token":"secret","pid":42})).unwrap();
        assert_eq!(read_control(&mut stream).unwrap()["ok"], true);
        worker.join().unwrap();
    }

    #[core::prelude::v1::test]
    fn native_launcher_shell_requests_enforce_target_and_authentication_boundaries() {
        let accepted = json!({"args":["vscode","workspace with spaces/source.rs"]});
        assert_eq!(open_in_arguments(&accepted).unwrap(), vec![std::ffi::OsString::from("vscode"), std::ffi::OsString::from("workspace with spaces/source.rs")]);
        for rejected in [json!({"args":["exec","command"]}), json!({"args":["vscode", ""]}), json!({"args":["vscode","bad\0path"]}), json!({"args":["vscode","bad\"path"]}), json!({"args":["vscode","x".repeat(131_073)]}), json!({"args":["vscode",42]}), json!({"args":["vscode"]})] {
            assert!(open_in_arguments(&rejected).is_err(), "{rejected}");
        }
        for kind in ["open-in", "open-external"] {
            let request = json!({"protocol":1,"kind":kind,"token":"shell-token","pid":42});
            assert_eq!(control_kind(&request, "shell-token", 42).unwrap(), kind);
            assert!(control_kind(&request, "other", 42).is_err());
            assert!(control_kind(&request, "shell-token", 43).is_err());
        }
        assert!(external_arguments(&json!({"args":["https://example.test/path?q=ok"]})).is_ok());
        for value in [json!({"args":["file:///tmp/a"]}),json!({"args":["javascript:alert(1)"]}),json!({"args":["https://example.test\0"]}),json!({"args":["https://"]}),json!({"args":["https://example.test", "extra"]})] {
            assert!(external_arguments(&value).is_err(), "{value}");
        }
    }

    fn record_fixture_event(root: &Path, event: &str) {
        let mut file = std::fs::OpenOptions::new().create(true).append(true).open(root.join("events.txt")).unwrap();
        writeln!(file,"{event}").unwrap();
    }

    fn fixture_ui_guard(home: &Path, session: &Value) -> crate::app::single_instance::SingleInstanceGuard {
        let scope = InstanceScope::new(home,&format!("{}-ui",field(session,"channel").unwrap())).unwrap();
        match acquire_single_instance_lock(scope,InstanceLaunch::new(Vec::new(),home.to_path_buf()).unwrap(),instance_inbox().clone()).unwrap() {
            InstanceStartup::Primary(guard) => guard,
            InstanceStartup::Forwarded => panic!("Previous UI retained its ownership across a cold restart"),
        }
    }

    fn wait_fixture_launch(expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(request) = instance_inbox().lock().unwrap().pop() {
                if request.argv.iter().any(|arg| arg == expected) { return; }
            }
            assert!(Instant::now() < deadline,"Missing launch handoff: {expected}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[core::prelude::v1::test]
    fn native_launcher_child_fixture() {
        if std::env::var_os(CHILD_SESSION_ENV).is_none() { return; }
        initialize_child_session().unwrap();
        let session = child_session().unwrap();
        let user_data = field(session,"userDataDir").unwrap();
        let root = Path::new(field(session,"workingDirectory").unwrap());
        let home = PathBuf::from(field(session,"homeDir").unwrap());
        let plan: Value = serde_json::from_slice(&std::fs::read(root.join("plan.json")).unwrap()).unwrap();
        let phase = std::fs::read_to_string(root.join("phase")).unwrap_or_default();
        let scenario = plan["scenario"].as_str().unwrap();
        let identity = host_identity();
        let environment = crate::app::lifecycle::native_launch_environment();
        assert_eq!(environment.version, identity.0);
        assert_eq!(environment.is_packaged, identity.1);
        let link = InstanceLaunch::new(vec!["kimi-code-canary://pr-preview/42".into()],home.clone()).unwrap();
        assert_eq!(crate::app::lifecycle::collect_native_launch(&link,&environment).actions,vec![crate::app::lifecycle::LaunchActionRequest::PrPreview { pr:42 }]);
        let runtime = super::super::pr_preview_runtime::get_pr_preview_runtime_context();
        if phase.is_empty() {
            assert!(runtime.is_none());
            let mut ui = fixture_ui_guard(&home,session);
            record_fixture_event(root,"original-start");
            mark_native_ready().unwrap();
            wait_fixture_launch("initial");
            if scenario == "environment-change" {
                std::fs::write(field(session,"runtimeEnvironmentPath").unwrap(),json!({"enabled":true,"overrides":{"KIMI_CODE_HOME":root.join("new-home"),"KIMI_CODE_BASE_URL":"http://127.0.0.1:32123"}}).to_string()).unwrap();
                std::fs::write(root.join("phase"),"environment").unwrap();
                request_environment_restart(&std::env::args().skip(1).collect::<Vec<_>>()).unwrap();
                ui.shutdown().unwrap();
                return;
            }
            std::fs::write(root.join("phase"),"preview").unwrap();
            write_persisted_pr_preview_state(user_data,&pr_preview_native::fixtures::selected_state(plan["target"].as_str().unwrap(),pr_preview_native::fixtures::SHA,plan["hash"].as_str().unwrap())).unwrap();
            #[cfg(unix)]
            if scenario == "restart-timeout" { super::super::pr_preview_processes::fixture_detached_task(root); }
            request_restart().unwrap();
            if scenario == "restart-timeout" {
                std::thread::sleep(Duration::from_secs(6));
                panic!("The supervisor failed to stop a stalled restart");
            }
            let primary = InstanceScope::new(&home,field(session,"channel").unwrap()).unwrap();
            let request = InstanceLaunch::new(vec!["during-restart".into()],home.clone()).unwrap();
            forward_to_primary(&primary,&request).unwrap();
            ui.shutdown().unwrap();
            return;
        }
        if scenario == "environment-change" {
            assert_eq!(phase,"environment");
            assert!(runtime.is_none());
            assert_eq!(home,root.join("new-home"));
            assert_eq!(std::env::var("KIMI_CODE_HOME").unwrap(),home.to_string_lossy());
            assert_eq!(std::env::var("KIMI_CODE_BASE_URL").unwrap(),"http://127.0.0.1:32123");
            let runtime_state = crate::app::runtime_environment::get_runtime_environment_state(&identity.0, identity.1, Path::new(field(session,"runtimeEnvironmentPath").unwrap()).parent().unwrap());
            assert!(runtime_state.enabled && runtime_state.applied_enabled);
            assert_eq!(runtime_state.applied_overrides.get("KIMI_CODE_HOME"), Some(&home.to_string_lossy().into_owned()));
            assert_eq!(runtime_state.applied_overrides.get("KIMI_CODE_BASE_URL").map(String::as_str), Some("http://127.0.0.1:32123"));
            assert_eq!(PathBuf::from(user_data),super::super::pr_preview::native_pr_preview_user_data_dir(&home,&identity.0,identity.1));
            let mut ui = fixture_ui_guard(&home,session);
            mark_native_ready().unwrap();
            wait_fixture_launch("after-env");
            record_fixture_event(root,"original-returned");
            ui.shutdown().unwrap();
            return;
        }
        if let Some(runtime) = runtime {
            assert_eq!(phase,"preview");
            assert_eq!(runtime.backend_executable,pr_preview_native::selected_native_bundle(user_data).unwrap().unwrap().backend.to_string_lossy().into_owned());
            assert_eq!(PathBuf::from(std::env::var_os("KIMI_DESKTOP_WEB_ASSETS").unwrap()),pr_preview_native::selected_native_bundle(user_data).unwrap().unwrap().web_assets);
            record_fixture_event(root,"preview-start");
            if scenario == "boot-crash" {
                #[cfg(unix)] super::super::pr_preview_processes::fixture_detached_task(root);
                std::process::exit(23);
            }
            let mut ui = fixture_ui_guard(&home,session);
            mark_native_ready().unwrap();
            wait_fixture_launch("during-restart");
            record_fixture_event(root,"handoff-received");
            std::fs::write(root.join("phase"),"returned").unwrap();
            let result = super::super::pr_preview::exitPrPreview(&super::super::pr_preview::native_pr_preview_service_deps());
            assert_eq!(result.status,crate::apps::desktop::src::shared::pr_preview::PrPreviewExitStatus::Relaunching);
            ui.shutdown().unwrap();
            return;
        }
        let mut ui = fixture_ui_guard(&home,session);
        let state = read_persisted_pr_preview_state(user_data);
        assert!(state["active"].is_null());
        assert!(state.get("native").is_none());
        #[cfg(unix)]
        if scenario == "boot-crash" || scenario == "restart-timeout" { super::super::pr_preview_processes::assert_fixture_tasks_stopped(root); }
        if scenario != "round-trip" {
            assert_eq!(state["lastRollback"]["pr"],42);
            assert_eq!(state["lastRollback"]["reason"],if scenario == "restart-timeout" {"crash-loop"} else {"boot-error"});
        }
        record_fixture_event(root,"original-returned");
        mark_native_ready().unwrap();
        if scenario != "round-trip" && scenario != "restart-timeout" { wait_fixture_launch("during-restart"); }
        ui.shutdown().unwrap();
    }

    fn launcher_fixture(scenario: &str) {
        let _guard = super::super::pr_preview_runtime::pr_preview_test_guard();
        let fixture = pr_preview_native::fixtures::Fixture::new();
        let home = fixture.0.join("home");
        std::fs::create_dir_all(&home).unwrap();
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&home,std::fs::Permissions::from_mode(0o700)).unwrap(); }
        let user_data = fixture.0.join("user-data");
        std::fs::create_dir_all(&user_data).unwrap();
        let user_data = user_data.to_str().unwrap();
        let executable = std::env::current_exe().unwrap().canonicalize().unwrap();
        let target = pr_preview_native::native_target();
        let bundle = pr_preview_native::native_bundle_dir(user_data,pr_preview_native::fixtures::SHA).unwrap();
        let (_,hash) = pr_preview_native::fixtures::write_bundle(&bundle,&target,pr_preview_native::fixtures::SHA,if scenario == "spawn-error" {None} else {Some(&executable)});
        std::fs::write(fixture.0.join("plan.json"),json!({"scenario":scenario,"target":target,"hash":hash}).to_string()).unwrap();
        let channel = "native-fixture";
        let scope = InstanceScope::new(&home,channel).unwrap();
        let inbox = std::sync::Arc::new(std::sync::Mutex::new(InstanceInbox::default()));
        let startup = InstanceLaunch::new(vec!["initial".into()],home.clone()).unwrap();
        let mut instance = match acquire_single_instance_lock(scope.clone(),startup,inbox.clone()).unwrap() {
            InstanceStartup::Primary(instance) => instance,
            InstanceStartup::Forwarded => panic!("Fixture scope is already owned"),
        };
        let ui_scope = InstanceScope::new(&home,&format!("{channel}-ui")).unwrap();
        let mut host = LauncherHost {sha256:pr_preview_native::sha256_file(&executable).unwrap(),executable,version:"1.0.0-canary.1".into(),packaged:true,
            channel:channel.into(),home:home.clone(),runtime_path:fixture.0.join("runtime-environment.json"),user_data:user_data.into(),cwd:fixture.0.clone(),args:vec!["native_launcher_child_fixture".into(),"--nocapture".into(),"--test-threads=1".into()],
            boot_timeout:Duration::from_secs(15),restart_timeout:if scenario == "restart-timeout" {Duration::from_millis(250)} else {Duration::from_secs(10)}};
        let outcome = run_native_frontend(&host,&inbox,&ui_scope).unwrap();
        if scenario == "environment-change" {
            struct EnvironmentRestore(Vec<(String,Option<std::ffi::OsString>)>);
            impl Drop for EnvironmentRestore {
                fn drop(&mut self) { for (key,value) in &self.0 { if let Some(value) = value { std::env::set_var(key,value); } else { std::env::remove_var(key); } } }
            }
            let _restore = EnvironmentRestore(crate::app::runtime_environment::RUNTIME_ENV_KEYS.iter().map(|key| (key.to_string(),std::env::var_os(key))).collect());
            let FrontendOutcome::RestartEnvironment(args) = outcome else { panic!("Missing environment restart handoff"); };
            assert_eq!(args,host.args);
            instance.release_for_relaunch().unwrap();
            refresh_launcher_environment(&mut host);
            assert_eq!(host.home,fixture.0.join("new-home"));
            let new_scope = InstanceScope::new(&host.home,&host.channel).unwrap();
            inbox.lock().unwrap().push(InstanceLaunch::new(vec!["after-env".into()],host.home.clone()).unwrap()).unwrap();
            instance = match acquire_single_instance_lock(new_scope.clone(),InstanceLaunch::new(Vec::new(),host.home.clone()).unwrap(),inbox.clone()).unwrap() {
                InstanceStartup::Primary(guard) => guard,
                InstanceStartup::Forwarded => panic!("New runtime home was already owned"),
            };
            let ui_scope = InstanceScope::new(&host.home,&format!("{}-ui",host.channel)).unwrap();
            assert_eq!(run_native_frontend(&host,&inbox,&ui_scope).unwrap(),FrontendOutcome::Exit(ExitCode::SUCCESS));
            instance.shutdown().unwrap();
            match acquire_single_instance_lock(new_scope,InstanceLaunch::new(Vec::new(),host.home.clone()).unwrap(),std::sync::Arc::new(std::sync::Mutex::new(InstanceInbox::default()))).unwrap() {
                InstanceStartup::Primary(mut guard) => guard.shutdown().unwrap(),
                InstanceStartup::Forwarded => panic!("New runtime home retained ownership after exit"),
            }
        } else { assert_eq!(outcome,FrontendOutcome::Exit(ExitCode::SUCCESS)); }
        instance.shutdown().unwrap();
        let events = std::fs::read_to_string(fixture.0.join("events.txt")).unwrap();
        assert!(events.starts_with("original-start\n"),"{events}");
        assert!(events.ends_with("original-returned\n"),"{events}");
        if scenario == "round-trip" { assert!(events.contains("preview-start\nhandoff-received\n"),"{events}"); }
        if scenario == "boot-crash" { assert!(events.contains("preview-start\n"),"{events}"); }
        if scenario == "spawn-error" || scenario == "restart-timeout" { assert!(!events.contains("preview-start"),"{events}"); }
        let cleanup_inbox = std::sync::Arc::new(std::sync::Mutex::new(InstanceInbox::default()));
        match acquire_single_instance_lock(scope,InstanceLaunch::new(Vec::new(),home).unwrap(),cleanup_inbox).unwrap() {
            InstanceStartup::Primary(mut recovered) => recovered.shutdown().unwrap(),
            InstanceStartup::Forwarded => panic!("Supervisor failed to release primary ownership"),
        }
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_refreshes_environment_and_home_scope_after_normal_exit() { launcher_fixture("environment-change"); }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_rejects_invalid_restart_argv_before_shutdown() {
        assert!(restart_arguments(&json!({"args":["good",42]})).is_err());
        assert!(restart_arguments(&json!({"args":["bad\0arg"]})).is_err());
        assert!(restart_arguments(&json!({"args":vec!["x";129]})).is_err());
        assert_eq!(restart_arguments(&json!({"args":["--flag","workspace with spaces"]})).unwrap(),vec![std::ffi::OsString::from("--flag"),std::ffi::OsString::from("workspace with spaces")]);
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_cross_process_activation_exit_and_handoff() { launcher_fixture("round-trip"); }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_restores_original_after_child_boot_crash() { launcher_fixture("boot-crash"); }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_restores_original_after_spawn_failure() { launcher_fixture("spawn-error"); }

    #[core::prelude::v1::test]
    fn native_pr_preview_launcher_recovers_stalled_restart_and_releases_ownership() { launcher_fixture("restart-timeout"); }
}
