use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const OWNER_ENV: &str = "KIMI_DESKTOP_PROCESS_OWNER";
pub const PROCESS_SWITCH: &str = "--native-owned-process";
const GUARDIAN_SWITCH: &str = "--native-owned-process-guardian";
const TIMEOUT: Duration = Duration::from_secs(5);
const MAX_GROUPS: usize = 4096;

#[cfg(unix)]
extern "C" {
    fn setpgid(pid: i32, group: i32) -> i32;
    fn getpgid(pid: i32) -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
}

fn frame(stream: &mut TcpStream, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    if bytes.len() > 2048 { return Err("Native process ownership frame exceeds limit".into()); }
    stream.set_write_timeout(Some(TIMEOUT)).map_err(|error| error.to_string())?;
    stream.write_all(&(bytes.len() as u32).to_le_bytes()).and_then(|_| stream.write_all(&bytes)).map_err(|error| error.to_string())
}

fn read_frame(stream: &mut TcpStream) -> Result<Value, String> {
    stream.set_read_timeout(Some(TIMEOUT)).map_err(|error| error.to_string())?;
    let mut size = [0; 4];
    stream.read_exact(&mut size).map_err(|error| error.to_string())?;
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > 2048 { return Err("Invalid native process ownership frame".into()); }
    let mut bytes = vec![0; size];
    stream.read_exact(&mut bytes).map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

pub struct NativeProcessOwner {
    pub environment: Option<String>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl NativeProcessOwner {
    pub fn start(executable: &Path) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        #[cfg(unix)]
        {
            let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(|error| error.to_string())?;
            listener.set_nonblocking(true).map_err(|error| error.to_string())?;
            let mut token = [0; 32];
            getrandom::fill(&mut token).map_err(|error| error.to_string())?;
            let token: String = token.iter().map(|byte| format!("{byte:02x}")).collect();
            let environment = json!({"protocol":1,"executable":executable,"address":listener.local_addr().map_err(|error| error.to_string())?.to_string(),"token":token}).to_string();
            let stopping = stop.clone();
            let worker = std::thread::Builder::new().name("native-process-owner".into()).spawn(move || own_groups(listener, &token, &stopping)).map_err(|error| error.to_string())?;
            return Ok(Self { environment: Some(environment), stop, worker: Some(worker) });
        }
        #[cfg(not(unix))]
        Ok(Self { environment: None, stop, worker: None })
    }

    pub fn shutdown(&mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        self.worker.take().map_or(Ok(()), |worker| worker.join().map_err(|_| "Native process ownership worker panicked".to_string())?)
    }
}

impl Drop for NativeProcessOwner {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() { eprintln!("native detached process cleanup failed: {error}"); }
    }
}

#[cfg(unix)]
struct OwnedGroup { stream: TcpStream, group: i32, guardian: i32 }

#[cfg(unix)]
fn own_groups(listener: TcpListener, token: &str, stop: &AtomicBool) -> Result<(), String> {
    let mut groups: Vec<OwnedGroup> = Vec::new();
    let mut failure = None;
    while !stop.load(Ordering::Acquire) {
        groups.retain_mut(|group| match group.stream.read(&mut [0; 1]) {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => true,
            Ok(0) => false,
            _ => { let _ = group.stream.shutdown(Shutdown::Both); false }
        });
        match listener.accept() {
            Ok((mut stream, peer)) if peer.ip().is_loopback() => {
                let registration = read_frame(&mut stream).and_then(|value| {
                    if value["protocol"] != 1 || value["token"].as_str() != Some(token) || groups.len() >= MAX_GROUPS { return Err("Native process ownership authentication or capacity failed".to_string()); }
                    let group = value["group"].as_i64().and_then(|value| i32::try_from(value).ok()).filter(|value| *value > 1).ok_or("Invalid owned process group")?;
                    let guardian = value["guardian"].as_i64().and_then(|value| i32::try_from(value).ok()).filter(|value| *value > 1 && *value != group).ok_or("Invalid owned process guardian")?;
                    // The live guardian pins its process-group ID until controller EOF kills that group.
                    if unsafe { getpgid(guardian) } != group || unsafe { getpgid(group) } != group { return Err("Owned process group has no live anchor".into()); }
                    Ok((group, guardian))
                });
                match registration {
                    Ok((group, guardian)) => {
                        if frame(&mut stream, &json!({"ok":true})).is_ok() && stream.set_nonblocking(true).is_ok() { groups.push(OwnedGroup { stream, group, guardian }); }
                    }
                    Err(error) => { let _ = frame(&mut stream, &json!({"ok":false,"error":error})); }
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => { failure = Some(error.to_string()); break; }
        }
    }
    for group in &groups { let _ = group.stream.shutdown(Shutdown::Both); }
    let deadline = Instant::now() + TIMEOUT;
    while groups.iter().any(|group| group_is_running(group.group).unwrap_or(true)) {
        if Instant::now() >= deadline {
            for group in &groups {
                if unsafe { getpgid(group.guardian) } == group.group { unsafe { kill(-group.group, 9); } }
            }
            failure = Some("Native process guardians did not acknowledge cleanup before deadline".into());
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    failure.map_or(Ok(()), Err)
}

fn helper_command(switch: &str) -> Result<Command, String> {
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    if cfg!(test) {
        command.args(["native_owned_process_entry_fixture", "--nocapture", "--test-threads=1"]).env("KIMI_DESKTOP_OWNED_FIXTURE_ENTRY", switch);
    } else { command.arg(switch); }
    Ok(command)
}

#[cfg(unix)]
fn group_is_running(group: i32) -> Result<bool, String> { group_has_work(group, -1) }

#[cfg(target_os = "linux")]
fn group_has_work(group: i32, guardian: i32) -> Result<bool, String> {
    for entry in std::fs::read_dir("/proc").map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let Some(pid) = entry.file_name().to_str().and_then(|name| name.parse::<i32>().ok()) else { continue; };
        if pid == guardian { continue; }
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else { continue; };
        let Some((_, fields)) = stat.rsplit_once(')') else { continue; };
        let fields: Vec<_> = fields.split_whitespace().take(3).collect();
        if fields.get(2).and_then(|value| value.parse::<i32>().ok()) == Some(group) && fields.first() != Some(&"Z") { return Ok(true); }
    }
    Ok(false)
}

#[cfg(target_os = "macos")]
fn group_has_work(group: i32, guardian: i32) -> Result<bool, String> {
    #[link(name = "proc")]
    extern "C" {
        fn proc_listpids(kind: u32, info: u32, buffer: *mut std::ffi::c_void, size: i32) -> i32;
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buffer: *mut std::ffi::c_void, size: i32) -> i32;
    }
    let mut capacity = 256;
    loop {
        let mut pids = vec![0_i32; capacity];
        let bytes = (pids.len() * std::mem::size_of::<i32>()) as i32;
        let read = unsafe { proc_listpids(2, group as u32, pids.as_mut_ptr().cast(), bytes) };
        if read < 0 { return Err(std::io::Error::last_os_error().to_string()); }
        if read < bytes {
            for pid in pids[..read as usize / 4].iter().filter(|pid| **pid > 0 && **pid != guardian) {
                let mut info = [0_u64; 17];
                let count = unsafe { proc_pidinfo(*pid, 3, 0, info.as_mut_ptr().cast(), 136) };
                if count == 136 {
                    let status = (info[0] >> 32) as u32;
                    if status != 5 { return Ok(true); }
                } else if unsafe { getpgid(*pid) } == group { return Ok(true); }
            }
            return Ok(false);
        }
        if capacity >= 1_048_576 { return Err("Native owned process inventory exceeds limit".into()); }
        capacity *= 2;
    }
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn group_has_work(group: i32, guardian: i32) -> Result<bool, String> { Err("Native process ownership is unsupported on this Unix platform".into()) }

#[cfg(unix)]
fn run_guardian() -> Result<(), String> {
    let owner: Value = serde_json::from_str(&std::env::var(OWNER_ENV).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    let address: SocketAddr = owner["address"].as_str().ok_or("Missing native process controller")?.parse().map_err(|_| "Invalid native process controller")?;
    if !address.ip().is_loopback() { return Err("Native process controller must use loopback".into()); }
    let guardian = i32::try_from(std::process::id()).map_err(|error| error.to_string())?;
    let group = unsafe { getpgid(0) };
    if group <= 1 || group == guardian { return Err("Native guardian has no owned group leader".into()); }
    let mut stream = TcpStream::connect_timeout(&address, TIMEOUT).map_err(|error| error.to_string())?;
    frame(&mut stream, &json!({"protocol":1,"token":owner["token"],"group":group,"guardian":guardian}))?;
    if read_frame(&mut stream)?["ok"] != true { return Err("Native process controller refused ownership".into()); }
    stream.set_read_timeout(Some(Duration::from_millis(100))).map_err(|error| error.to_string())?;
    extern "C" { fn signal(signal: i32, handler: usize) -> usize; }
    for signal_number in [1, 2, 3, 15] { unsafe { signal(signal_number, 1); } }
    std::io::stdout().write_all(b"\nKIMI_NATIVE_PROCESS_ARMED\n").and_then(|_| std::io::stdout().flush()).map_err(|error| error.to_string())?;
    // These are guardian-only descriptors; the target's inherited stdio remains untouched.
    extern "C" { fn close(fd: i32) -> i32; }
    unsafe { close(0); close(1); close(2); }
    loop {
        match stream.read(&mut [0; 1]) {
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {
                if matches!(group_has_work(group, guardian), Ok(false)) { break; }
            }
            _ => break,
        }
    }
    unsafe { kill(-group, 9); }
    Err("Native owned process group could not be terminated".into())
}

#[cfg(unix)]
fn run_process(args: &[std::ffi::OsString]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let command = args.first().ok_or("Native owned process requires a command")?;
    if unsafe { getpgid(0) } != std::process::id() as i32 && unsafe { setpgid(0, 0) } != 0 { return Err(std::io::Error::last_os_error().to_string()); }
    protect_current_group()?;
    let error = Command::new(command).args(&args[1..]).exec();
    Err(format!("Native owned process could not execute {:?}: {error}", command))
}

#[cfg(unix)]
pub fn protect_current_group() -> Result<(), String> {
    let owner: Value = serde_json::from_str(&std::env::var(OWNER_ENV).map_err(|error| error.to_string())?).map_err(|error| error.to_string())?;
    let executable = owner["executable"].as_str().filter(|value| Path::new(value).is_absolute()).ok_or("Native process owner executable is invalid")?;
    let mut command = helper_command(GUARDIAN_SWITCH)?;
    command = if cfg!(test) { command } else { let mut command = Command::new(executable); command.arg(GUARDIAN_SWITCH); command };
    let mut guardian = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|error| error.to_string())?;
    use std::io::BufRead;
    let output = guardian.stdout.take().ok_or("Native guardian did not expose readiness")?;
    let mut output = std::io::BufReader::new(output.take(4096));
    let mut line = String::new();
    loop {
        line.clear();
        if output.read_line(&mut line).map_err(|error| error.to_string())? == 0 { let _ = guardian.wait(); return Err("Native process could not establish supervised ownership".into()); }
        if line.trim() == "KIMI_NATIVE_PROCESS_ARMED" { break; }
    }
    Ok(())
}

pub fn run_entry(args: &[std::ffi::OsString]) -> Option<ExitCode> {
    let switch = args.get(1)?.to_str()?;
    if ![PROCESS_SWITCH, GUARDIAN_SWITCH].contains(&switch) { return None; }
    #[cfg(unix)]
    let result = if switch == GUARDIAN_SWITCH { run_guardian() } else if args.get(2).is_some_and(|value| value == "--") { run_process(&args[3..]) } else { Err("Native owned process requires -- before its command".into()) };
    #[cfg(not(unix))]
    let result: Result<(), String> = Err("Native process ownership helpers are Unix-only".into());
    if let Err(error) = result { eprintln!("native process ownership failed: {error}"); }
    Some(ExitCode::FAILURE)
}

#[cfg(all(test, unix))]
fn fixture_pid(root: &Path, name: &str) -> i32 {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(pid) = std::fs::read_to_string(root.join(name)).ok().and_then(|value| value.trim().parse::<i32>().ok()).filter(|pid| *pid > 1) { return pid; }
        assert!(Instant::now() < deadline, "Owned task did not report its PID");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(test, unix))]
pub(crate) fn fixture_detached_task(root: &Path) {
    let child = helper_command(PROCESS_SWITCH).unwrap().env("KIMI_DESKTOP_OWNED_FIXTURE_SCRIPT", "sleep 600 & echo $! > detached-descendant; echo $$ > detached-leader; wait")
        .current_dir(root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let descendant = fixture_pid(root,"detached-descendant");
    assert_eq!(fixture_pid(root,"detached-leader"),child.id() as i32);
    assert_eq!(unsafe { getpgid(descendant) },child.id() as i32);
    assert!(group_is_running(child.id() as i32).unwrap());
}

#[cfg(all(test, unix))]
pub(crate) fn assert_fixture_tasks_stopped(root: &Path) {
    let pid = std::fs::read_to_string(root.join("detached-leader")).unwrap().trim().parse::<i32>().unwrap();
    assert!(!group_is_running(pid).unwrap(), "Detached command survived native frontend cleanup");
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn native_owned_process_entry_fixture() {
        let Ok(switch) = std::env::var("KIMI_DESKTOP_OWNED_FIXTURE_ENTRY") else { return; };
        let mut args = vec!["fixture".into(), switch.into()];
        if args[1] == PROCESS_SWITCH { args.extend(["--".into(), "/bin/sh".into(), "-c".into(), std::env::var("KIMI_DESKTOP_OWNED_FIXTURE_SCRIPT").unwrap().into()]); }
        std::process::exit(if run_entry(&args) == Some(ExitCode::SUCCESS) { 0 } else { 1 });
    }

    #[core::prelude::v1::test]
    fn native_pr_preview_owns_detached_command_and_descendants_until_controller_closes() {
        let fixture = super::super::pr_preview_native::fixtures::Fixture::new();
        let mut owner = NativeProcessOwner::start(&std::env::current_exe().unwrap()).unwrap();
        let mut child = helper_command(PROCESS_SWITCH).unwrap().env(OWNER_ENV, owner.environment.as_ref().unwrap())
            .env("KIMI_DESKTOP_OWNED_FIXTURE_SCRIPT", "sleep 600 & echo $! > descendant; echo $$ > leader; wait")
            .current_dir(&fixture.0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let descendant = fixture_pid(&fixture.0,"descendant");
        assert_eq!(fixture_pid(&fixture.0,"leader"),child.id() as i32);
        assert_eq!(unsafe { getpgid(descendant) }, child.id() as i32);
        owner.shutdown().unwrap();
        assert!(!child.wait().unwrap().success());
        assert!(!group_is_running(child.id() as i32).unwrap());
    }
}
