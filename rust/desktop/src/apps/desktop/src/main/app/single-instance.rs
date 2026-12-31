//! Cross-process desktop ownership and authenticated local launch handoff.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const INSTANCE_MAX_FRAME: usize = 64 * 1024;
pub const INSTANCE_MAX_PENDING: usize = 64;
const INSTANCE_MAX_PENDING_BYTES: usize = 1024 * 1024;
const INSTANCE_IO_TIMEOUT: Duration = Duration::from_millis(750);
const INSTANCE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstanceLaunch {
    pub id: String,
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub focus: bool,
}

impl InstanceLaunch {
    pub fn new(argv: Vec<String>, cwd: PathBuf) -> io::Result<Self> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(|error| io::Error::other(error.to_string()))?;
        let id = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let request = Self { id, argv, cwd, focus: false };
        request.validate()?;
        Ok(request)
    }

    fn validate(&self) -> io::Result<()> {
        if self.id.len() != 32 || !self.id.bytes().all(|byte| byte.is_ascii_hexdigit())
            || self.argv.len() > 128 || !self.cwd.is_absolute()
            || self.cwd.to_str().is_none_or(|cwd| cwd.len() > 8192 || cwd.contains('\0'))
            || self.argv.iter().any(|arg| arg.len() > 16 * 1024 || arg.contains('\0'))
            || self.byte_len() > INSTANCE_MAX_FRAME - 2048 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid or oversized desktop launch request"));
        }
        Ok(())
    }

    fn byte_len(&self) -> usize {
        self.argv.iter().map(String::len).sum::<usize>() + self.cwd.as_os_str().len() + self.id.len()
    }

    fn encode(&self, scope: &str) -> io::Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(&json!({
            "protocol": 1, "scope": scope, "id": self.id, "argv": self.argv,
            "cwd": self.cwd, "pid": std::process::id(),
        })).map_err(io::Error::other)?;
        if bytes.len() > INSTANCE_MAX_FRAME { return Err(io::Error::new(io::ErrorKind::InvalidInput, "desktop launch frame exceeds limit")); }
        Ok(bytes)
    }

    fn decode(bytes: &[u8], scope: &str, peer_pid: Option<u32>) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid desktop launch protocol or peer identity");
        let value: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        if value.get("protocol").and_then(Value::as_u64) != Some(1)
            || value.get("scope").and_then(Value::as_str) != Some(scope)
            || peer_pid.is_some_and(|pid| value.get("pid").and_then(Value::as_u64) != Some(pid as u64)) {
            return Err(invalid());
        }
        let argv = value.get("argv").and_then(Value::as_array).filter(|args| args.len() <= 128)
            .ok_or_else(invalid)?.iter().map(|arg| arg.as_str().map(str::to_string).ok_or_else(invalid))
            .collect::<io::Result<Vec<_>>>()?;
        let request = Self {
            id: value.get("id").and_then(Value::as_str).ok_or_else(invalid)?.to_string(),
            argv,
            cwd: PathBuf::from(value.get("cwd").and_then(Value::as_str).ok_or_else(invalid)?),
            focus: true,
        };
        request.validate()?;
        Ok(request)
    }
}

#[derive(Default)]
pub struct InstanceInbox {
    pending: VecDeque<InstanceLaunch>,
    accepted: VecDeque<String>,
    bytes: usize,
    focus_pending: bool,
    closed: bool,
}

impl InstanceInbox {
    pub fn push(&mut self, request: InstanceLaunch) -> io::Result<()> {
        request.validate()?;
        if self.closed { return Err(io::Error::new(io::ErrorKind::NotConnected, "desktop is shutting down")); }
        if self.accepted.contains(&request.id) { return Ok(()); }
        if self.pending.len() >= INSTANCE_MAX_PENDING || self.bytes + request.byte_len() > INSTANCE_MAX_PENDING_BYTES {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "desktop launch queue is full; retry after the window is ready"));
        }
        self.focus_pending |= request.focus;
        self.bytes += request.byte_len();
        self.accepted.push_back(request.id.clone());
        if self.accepted.len() > INSTANCE_MAX_PENDING * 2 { self.accepted.pop_front(); }
        self.pending.push_back(request);
        Ok(())
    }

    pub fn pop(&mut self) -> Option<InstanceLaunch> {
        let request = self.pending.pop_front()?;
        self.bytes -= request.byte_len();
        Some(request)
    }

    pub fn front(&self) -> Option<&InstanceLaunch> { self.pending.front() }

    pub fn acknowledge(&mut self, id: &str) {
        if self.pending.front().is_some_and(|request| request.id == id) { self.pop(); }
    }

    pub fn take_focus(&mut self) -> bool { std::mem::take(&mut self.focus_pending) }
}

pub fn instance_inbox() -> &'static Arc<Mutex<InstanceInbox>> {
    static INBOX: OnceLock<Arc<Mutex<InstanceInbox>>> = OnceLock::new();
    INBOX.get_or_init(|| Arc::new(Mutex::new(InstanceInbox::default())))
}

#[derive(Clone)]
pub struct InstanceScope {
    key: String,
    home: PathBuf,
    owner: platform::Owner,
}

impl InstanceScope {
    pub fn new(home: &Path, channel: &str) -> io::Result<Self> {
        if channel.is_empty() || channel.len() > 64 || !channel.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid desktop instance channel"));
        }
        std::fs::create_dir_all(home)?;
        let home = home.canonicalize()?;
        let owner = platform::current_owner()?;
        let mut path = home.to_str().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "desktop instance home must be valid Unicode"))?.to_string();
        if cfg!(windows) { path = path.to_lowercase(); }
        let key = format!("{:x}", Sha256::digest(format!("kimi-native-desktop\0{path}\0{channel}\0{}", owner.identity()).as_bytes()));
        Ok(Self { key, home, owner })
    }
}

pub enum InstanceStartup {
    Primary(SingleInstanceGuard),
    Forwarded,
}

pub struct SingleInstanceGuard {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<io::Result<()>>>,
    ownership: Option<platform::Ownership>,
    inbox: Arc<Mutex<InstanceInbox>>,
}

impl SingleInstanceGuard {
    pub fn stop_accepting(&mut self) -> io::Result<()> {
        let queue = self.inbox.lock().map(|mut inbox| inbox.closed = true)
            .map_err(|_| io::Error::other("desktop launch queue poisoned"));
        self.stop.store(true, Ordering::Release);
        let worker = self.worker.take().map_or(Ok(()), |worker| {
            worker.join().map_err(|_| io::Error::other("desktop instance listener panicked"))?
        });
        queue.and(worker)
    }

    pub fn release_for_relaunch(&mut self) -> io::Result<()> {
        self.stop.store(true, Ordering::Release);
        let result = self.worker.take().map_or(Ok(()), |worker| worker.join().map_err(|_| io::Error::other("desktop instance listener panicked"))?);
        self.ownership.take();
        result
    }

    pub fn shutdown(&mut self) -> io::Result<()> {
        let listener = self.stop_accepting();
        self.ownership.take();
        listener
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if self.worker.is_some() || self.ownership.is_some() {
            if let Err(error) = self.shutdown() { eprintln!("desktop single-instance shutdown failed: {error}"); }
        }
    }
}

pub fn acquire_single_instance_lock(scope: InstanceScope, startup: InstanceLaunch, inbox: Arc<Mutex<InstanceInbox>>) -> io::Result<InstanceStartup> {
    let frame = startup.encode(&scope.key)?;
    let deadline = Instant::now() + INSTANCE_CONNECT_TIMEOUT;
    loop {
        if let Some(ownership) = platform::try_own(&scope)? {
            let listener = platform::Listener::bind(&scope)?;
            {
                let mut inbox = inbox.lock().map_err(|_| io::Error::other("desktop launch queue poisoned"))?;
                inbox.closed = false;
                inbox.push(startup.clone())?;
            }
            let stop = Arc::new(AtomicBool::new(false));
            let worker_stop = stop.clone();
            let worker_inbox = inbox.clone();
            let key = scope.key.clone();
            let worker = thread::Builder::new().name("desktop-instance".into()).spawn(move || serve(listener, key, worker_inbox, worker_stop))?;
            return Ok(InstanceStartup::Primary(SingleInstanceGuard { stop, worker: Some(worker), ownership: Some(ownership), inbox }));
        }
        match forward(&scope, &frame) {
            Ok(()) => return Ok(InstanceStartup::Forwarded),
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(io::Error::new(error.kind(), format!("desktop launch handoff failed: {error}"))),
        }
    }
}

fn read_bytes(stream: &mut impl Read, bytes: &mut [u8], deadline: Instant, stop: Option<&AtomicBool>) -> io::Result<()> {
    let mut offset = 0;
    while offset < bytes.len() {
        if Instant::now() >= deadline || stop.is_some_and(|stop| stop.load(Ordering::Acquire)) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "desktop instance read timed out"));
        }
        match stream.read(&mut bytes[offset..]) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "desktop instance disconnected")),
            Ok(read) => offset += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(3)),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn read_frame(stream: &mut impl Read, limit: usize, stop: Option<&AtomicBool>) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + INSTANCE_IO_TIMEOUT;
    let mut header = [0u8; 4];
    read_bytes(stream, &mut header, deadline, stop)?;
    let len = u32::from_le_bytes(header) as usize;
    if len == 0 || len > limit { return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid desktop instance frame size")); }
    let mut bytes = vec![0; len];
    read_bytes(stream, &mut bytes, deadline, stop)?;
    Ok(bytes)
}

fn write_frame(stream: &mut impl Write, bytes: &[u8], stop: Option<&AtomicBool>) -> io::Result<()> {
    let mut frame = Vec::with_capacity(bytes.len() + 4);
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(bytes);
    let deadline = Instant::now() + INSTANCE_IO_TIMEOUT;
    let mut offset = 0;
    while offset < frame.len() {
        if Instant::now() >= deadline || stop.is_some_and(|stop| stop.load(Ordering::Acquire)) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "desktop instance write timed out"));
        }
        match stream.write(&frame[offset..]) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "desktop instance disconnected")),
            Ok(written) => offset += written,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(3)),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub fn forward_to_primary(scope: &InstanceScope, request: &InstanceLaunch) -> io::Result<()> {
    forward(scope, &request.encode(&scope.key)?)
}

fn forward(scope: &InstanceScope, bytes: &[u8]) -> io::Result<()> {
    let mut connection = platform::connect(scope)?;
    write_frame(&mut connection, bytes, None)?;
    let reply = read_frame(&mut connection, 1024, None)?;
    let _ = write_frame(&mut connection, b"received", None);
    let reply: Value = serde_json::from_slice(&reply).map_err(io::Error::other)?;
    if reply.get("ok").and_then(Value::as_bool) == Some(true) { return Ok(()); }
    let code = reply.get("code").and_then(Value::as_str).unwrap_or("rejected");
    Err(io::Error::new(if code == "busy" { io::ErrorKind::WouldBlock } else { io::ErrorKind::PermissionDenied }, format!("primary instance rejected launch ({code})")))
}

fn serve(mut listener: platform::Listener, key: String, inbox: Arc<Mutex<InstanceInbox>>, stop: Arc<AtomicBool>) -> io::Result<()> {
    while !stop.load(Ordering::Acquire) {
        let mut connection = match listener.accept() {
            Ok(Some(connection)) => connection,
            Ok(None) => { thread::sleep(Duration::from_millis(10)); continue; }
            Err(error) if matches!(error.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe) => continue,
            Err(error) => return Err(error),
        };
        let result = read_frame(&mut connection, INSTANCE_MAX_FRAME, Some(&stop)).and_then(|bytes| {
            let request = InstanceLaunch::decode(&bytes, &key, connection.peer_pid())?;
            inbox.lock().map_err(|_| io::Error::other("desktop launch queue poisoned"))?.push(request)
        });
        let reply = match result {
            Ok(()) => json!({ "ok": true }),
            Err(error) => json!({ "ok": false, "code": if error.kind() == io::ErrorKind::WouldBlock { "busy" } else { "rejected" } }),
        };
        if write_frame(&mut connection, reply.to_string().as_bytes(), Some(&stop)).is_ok() {
            let _ = read_frame(&mut connection, 8, Some(&stop));
        }
    }
    Ok(())
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};

    type Handle = *mut c_void;
    #[repr(C)]
    struct SecurityAttributes { size: u32, descriptor: *mut c_void, inherit: i32 }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(security: *const SecurityAttributes, initial_owner: i32, name: *const u16) -> Handle;
        fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
        fn ReleaseMutex(handle: Handle) -> i32;
        fn CloseHandle(handle: isize) -> i32;
        fn GetCurrentProcess() -> isize;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
        fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, instances: u32, out_size: u32, in_size: u32, timeout: u32, security: *const SecurityAttributes) -> Handle;
        fn ConnectNamedPipe(pipe: Handle, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(pipe: Handle) -> i32;
        fn GetNamedPipeClientProcessId(pipe: Handle, pid: *mut u32) -> i32;
        fn GetNamedPipeServerProcessId(pipe: Handle, pid: *mut u32) -> i32;
        fn CreateFileW(name: *const u16, access: u32, sharing: u32, security: *const SecurityAttributes, disposition: u32, flags: u32, template: Handle) -> Handle;
        fn SetNamedPipeHandleState(pipe: Handle, mode: *const u32, count: *const u32, timeout: *const u32) -> i32;
        fn ReadFile(file: Handle, buffer: *mut c_void, bytes: u32, read: *mut u32, overlapped: *mut c_void) -> i32;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(token: Handle, class: u32, information: *mut c_void, len: u32, returned: *mut u32) -> i32;
        fn ConvertSidToStringSidW(sid: *const c_void, text: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut c_void, size: *mut u32) -> i32;
    }
    #[link(name = "user32")]
    extern "system" { fn AllowSetForegroundWindow(pid: u32) -> i32; }

    fn wide(value: &str) -> Vec<u16> { value.encode_utf16().chain(Some(0)).collect() }
    struct OwnedHandle(Handle);
    impl Drop for OwnedHandle { fn drop(&mut self) { unsafe { CloseHandle(self.0 as isize); } } }

    fn sid_for_process(process: Handle) -> io::Result<String> {
        let mut token = std::ptr::null_mut();
        if unsafe { OpenProcessToken(process, 8, &mut token) } == 0 { return Err(io::Error::last_os_error()); }
        let token = OwnedHandle(token);
        let mut size = 0;
        unsafe { GetTokenInformation(token.0, 1, std::ptr::null_mut(), 0, &mut size); }
        if size == 0 || size > 64 * 1024 { return Err(io::Error::other("invalid process token size")); }
        let mut buffer = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
        if unsafe { GetTokenInformation(token.0, 1, buffer.as_mut_ptr().cast(), size, &mut size) } == 0 { return Err(io::Error::last_os_error()); }
        let sid = unsafe { *(buffer.as_ptr().cast::<*const c_void>()) };
        let mut text = std::ptr::null_mut();
        if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 { return Err(io::Error::last_os_error()); }
        let mut len = 0;
        while len < 1024 && unsafe { *text.add(len) } != 0 { len += 1; }
        let result = if len < 1024 { String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }).map_err(io::Error::other) }
            else { Err(io::Error::other("invalid process SID")) };
        unsafe { LocalFree(text.cast()); }
        result
    }

    #[derive(Clone)]
    pub struct Owner { sid: String, session: u32 }
    impl Owner { pub fn identity(&self) -> String { format!("{}:{}", self.sid, self.session) } }
    pub fn current_owner() -> io::Result<Owner> {
        let mut session = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 { return Err(io::Error::last_os_error()); }
        Ok(Owner { sid: sid_for_process(unsafe { GetCurrentProcess() } as Handle)?, session })
    }

    fn verify_peer(pid: u32, owner: &Owner) -> io::Result<()> {
        let process = unsafe { OpenProcess(0x1000, 0, pid) } as Handle;
        if process.is_null() { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "cannot authenticate desktop IPC peer")); }
        let process = OwnedHandle(process);
        let mut session = u32::MAX;
        if sid_for_process(process.0)? != owner.sid || unsafe { ProcessIdToSessionId(pid, &mut session) } == 0 || session != owner.session {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "desktop IPC peer belongs to a different user or logon session"));
        }
        Ok(())
    }

    struct Security(*mut c_void);
    impl Security {
        fn new(owner: &Owner) -> io::Result<Self> {
            let sddl = wide(&format!("D:P(A;;GA;;;{})", owner.sid));
            let mut descriptor = std::ptr::null_mut();
            if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut descriptor, std::ptr::null_mut()) } == 0 { return Err(io::Error::last_os_error()); }
            Ok(Self(descriptor))
        }
        fn attributes(&self) -> SecurityAttributes { SecurityAttributes { size: std::mem::size_of::<SecurityAttributes>() as u32, descriptor: self.0, inherit: 0 } }
    }
    impl Drop for Security { fn drop(&mut self) { unsafe { LocalFree(self.0); } } }

    fn owned_scopes() -> &'static Mutex<HashSet<String>> {
        static SCOPES: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
        SCOPES.get_or_init(|| Mutex::new(HashSet::new()))
    }
    pub struct Ownership { mutex: OwnedHandle, key: String, _thread_bound: std::marker::PhantomData<std::rc::Rc<()>> }
    impl Drop for Ownership {
        fn drop(&mut self) {
            unsafe { ReleaseMutex(self.mutex.0); }
            if let Ok(mut scopes) = owned_scopes().lock() { scopes.remove(&self.key); }
        }
    }
    pub fn try_own(scope: &InstanceScope) -> io::Result<Option<Ownership>> {
        let mut scopes = owned_scopes().lock().map_err(|_| io::Error::other("desktop instance ownership poisoned"))?;
        if scopes.contains(&scope.key) { return Ok(None); }
        let security = Security::new(&scope.owner)?;
        let attributes = security.attributes();
        let name = wide(&format!("Local\\KimiCodeDesktop-{}", scope.key));
        let handle = unsafe { CreateMutexW(&attributes, 0, name.as_ptr()) };
        if handle.is_null() { return Err(io::Error::last_os_error()); }
        let mutex = OwnedHandle(handle);
        match unsafe { WaitForSingleObject(handle, 0) } {
            0 | 0x80 => {
                scopes.insert(scope.key.clone());
                Ok(Some(Ownership { mutex, key: scope.key.clone(), _thread_bound: std::marker::PhantomData }))
            }
            0x102 => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }

    fn pipe_name(scope: &InstanceScope) -> Vec<u16> { wide(&format!(r"\\.\pipe\KimiCodeDesktop-{}", scope.key)) }
    pub struct Listener { file: File, owner: Owner }
    impl Listener {
        pub fn bind(scope: &InstanceScope) -> io::Result<Self> {
            let security = Security::new(&scope.owner)?;
            let attributes = security.attributes();
            let name = pipe_name(scope);
            let handle = unsafe { CreateNamedPipeW(name.as_ptr(), 3 | 0x80000, 1 | 8, 1,
                (INSTANCE_MAX_FRAME + 4) as u32, (INSTANCE_MAX_FRAME + 4) as u32, 0, &attributes) };
            if handle as isize == -1 { return Err(io::Error::last_os_error()); }
            Ok(Self { file: unsafe { File::from_raw_handle(handle) }, owner: scope.owner.clone() })
        }
        pub fn accept(&mut self) -> io::Result<Option<Connection>> {
            let handle = self.file.as_raw_handle();
            if unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0 { return Ok(None); }
            match io::Error::last_os_error().raw_os_error() {
                Some(535) => {}
                Some(536) => return Ok(None),
                Some(232) => { unsafe { DisconnectNamedPipe(handle); } return Ok(None); }
                _ => return Err(io::Error::last_os_error()),
            }
            let mut pid = 0;
            let result = if unsafe { GetNamedPipeClientProcessId(handle, &mut pid) } == 0 {
                Err(io::Error::new(io::ErrorKind::ConnectionReset, "desktop IPC client disconnected before authentication"))
            } else { verify_peer(pid, &self.owner) };
            if let Err(error) = result { unsafe { DisconnectNamedPipe(handle); } return Err(error); }
            match self.file.try_clone() {
                Ok(file) => Ok(Some(Connection { file, pid, server: true })),
                Err(error) => { unsafe { DisconnectNamedPipe(handle); } Err(error) }
            }
        }
    }

    pub struct Connection { file: File, pid: u32, server: bool }
    impl Connection { pub fn peer_pid(&self) -> Option<u32> { Some(self.pid) } }
    impl Read for Connection {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            let mut read = 0;
            let length = bytes.len().min(u32::MAX as usize) as u32;
            let result = unsafe {
                ReadFile(self.file.as_raw_handle(), bytes.as_mut_ptr().cast(), length, &mut read, std::ptr::null_mut())
            };
            if result != 0 { return Ok(read as usize); }
            let error = io::Error::last_os_error();
            Err(if error.raw_os_error() == Some(232) { io::ErrorKind::WouldBlock.into() } else { error })
        }
    }
    impl Write for Connection {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            match self.file.write(bytes) {
                Ok(0) if !bytes.is_empty() => Err(io::ErrorKind::WouldBlock.into()),
                result => result,
            }
        }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    impl Drop for Connection { fn drop(&mut self) { if self.server { unsafe { DisconnectNamedPipe(self.file.as_raw_handle()); } } } }
    pub fn connect(scope: &InstanceScope) -> io::Result<Connection> {
        let name = pipe_name(scope);
        let handle = unsafe { CreateFileW(name.as_ptr(), 0xc0000000, 0, std::ptr::null(), 3, 0x110000, std::ptr::null_mut()) };
        if handle as isize == -1 {
            let error = io::Error::last_os_error();
            return Err(if error.raw_os_error() == Some(231) { io::ErrorKind::WouldBlock.into() } else { error });
        }
        let file = unsafe { File::from_raw_handle(handle) };
        let mut pid = 0;
        if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) } == 0 { return Err(io::Error::last_os_error()); }
        verify_peer(pid, &scope.owner)?;
        let mode = 1u32;
        if unsafe { SetNamedPipeHandleState(handle, &mode, std::ptr::null(), std::ptr::null()) } == 0 { return Err(io::Error::last_os_error()); }
        unsafe { AllowSetForegroundWindow(pid); }
        Ok(Connection { file, pid, server: false })
    }

    #[cfg(test)]
    #[core::prelude::v1::test]
    fn authenticates_kernel_process_user_and_logon_session() {
        let owner = current_owner().unwrap();
        verify_peer(std::process::id(), &owner).unwrap();
        let foreign_user = Owner { sid: format!("{}-1", owner.sid), session: owner.session };
        assert_eq!(verify_peer(std::process::id(), &foreign_user).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        let foreign_session = Owner { sid: owner.sid, session: owner.session.wrapping_add(1) };
        assert_eq!(verify_peer(std::process::id(), &foreign_session).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::fs::{DirBuilder, File, OpenOptions, TryLockError};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};

    #[cfg(any(target_os = "linux", target_os = "android"))]
    type PollCount = usize;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    type PollCount = u32;
    #[repr(C)]
    struct PollFd { fd: i32, events: i16, revents: i16 }
    extern "C" {
        fn geteuid() -> u32;
        fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
        #[link_name = "connect"]
        fn connect_socket(fd: i32, address: *const std::ffi::c_void, length: u32) -> i32;
        fn fcntl(fd: i32, command: i32, ...) -> i32;
        fn poll(descriptors: *mut PollFd, count: PollCount, timeout: i32) -> i32;
        fn getsockopt(fd: i32, level: i32, option: i32, value: *mut std::ffi::c_void, len: *mut u32) -> i32;
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    extern "C" { fn getpeereid(fd: i32, uid: *mut u32, gid: *mut u32) -> i32; }

    #[derive(Clone)]
    pub struct Owner(u32);
    impl Owner { pub fn identity(&self) -> String { self.0.to_string() } }
    pub fn current_owner() -> io::Result<Owner> { Ok(Owner(unsafe { geteuid() })) }
    fn directory(scope: &InstanceScope) -> PathBuf { scope.home.join(format!(".desktop-instance-{}", &scope.key[..20])) }
    fn socket_path(scope: &InstanceScope) -> PathBuf { directory(scope).join("launch.sock") }

    fn socket_address_path(path: &Path) -> io::Result<PathBuf> {
        let mut base = std::env::current_dir()?;
        let mut relative = PathBuf::new();
        loop {
            if let Ok(suffix) = path.strip_prefix(&base) {
                relative.push(suffix);
                return Ok(if relative.as_os_str().len() < path.as_os_str().len() { relative } else { path.to_path_buf() });
            }
            if !base.pop() { return Ok(path.to_path_buf()); }
            relative.push("..");
        }
    }

    fn private_directory(scope: &InstanceScope) -> io::Result<PathBuf> {
        let home = std::fs::metadata(&scope.home)?;
        if home.uid() != scope.owner.0 || home.mode() & 0o022 != 0 { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "desktop instance home must be owned by the current user and not writable by other users")); }
        let path = directory(scope);
        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        let metadata = std::fs::symlink_metadata(&path)?;
        if !metadata.is_dir() || metadata.uid() != scope.owner.0 || metadata.mode() & 0o077 != 0 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "desktop instance directory is not private to the current user"));
        }
        Ok(path)
    }

    pub struct Ownership { file: File }
    pub fn try_own(scope: &InstanceScope) -> io::Result<Option<Ownership>> {
        let dir = private_directory(scope)?;
        let path = dir.join("owner.lock");
        match OpenOptions::new().create_new(true).read(true).write(true).mode(0o600).open(&path) {
            Ok(file) => lock(file, scope),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                let metadata = std::fs::symlink_metadata(&path)?;
                if !metadata.is_file() || metadata.uid() != scope.owner.0 || metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "unsafe desktop lock file"));
                }
                lock(OpenOptions::new().read(true).write(true).open(path)?, scope)
            }
            Err(error) => Err(error),
        }
    }
    fn lock(file: File, scope: &InstanceScope) -> io::Result<Option<Ownership>> {
        let metadata = file.metadata()?;
        if metadata.uid() != scope.owner.0 || metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 { return Err(io::ErrorKind::PermissionDenied.into()); }
        match file.try_lock() {
            Ok(()) => Ok(Some(Ownership { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    fn peer(stream: &UnixStream, owner: &Owner) -> io::Result<Option<u32>> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            #[repr(C)] struct Credentials { pid: i32, uid: u32, gid: u32 }
            let mut credentials = Credentials { pid: 0, uid: u32::MAX, gid: u32::MAX };
            let mut len = std::mem::size_of::<Credentials>() as u32;
            if unsafe { getsockopt(stream.as_raw_fd(), 1, 17, (&mut credentials as *mut Credentials).cast(), &mut len) } != 0 { return Err(io::Error::last_os_error()); }
            if len != std::mem::size_of::<Credentials>() as u32 || credentials.uid != owner.0 { return Err(io::ErrorKind::PermissionDenied.into()); }
            Ok(Some(credentials.pid as u32))
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            let mut uid = u32::MAX;
            let mut gid = u32::MAX;
            if unsafe { getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 { return Err(io::Error::last_os_error()); }
            if uid != owner.0 { return Err(io::ErrorKind::PermissionDenied.into()); }
            Ok(None)
        }
    }
    pub struct Listener { socket: UnixListener, path: PathBuf, owner: Owner }
    impl Listener {
        pub fn bind(scope: &InstanceScope) -> io::Result<Self> {
            let path = socket_path(scope);
            match std::fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.file_type().is_socket() && metadata.uid() == scope.owner.0 => std::fs::remove_file(&path)?,
                Ok(_) => return Err(io::Error::new(io::ErrorKind::PermissionDenied, "unsafe desktop IPC socket path")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let socket = UnixListener::bind(socket_address_path(&path)?)?;
            socket.set_nonblocking(true)?;
            Ok(Self { socket, path, owner: scope.owner.clone() })
        }
        pub fn accept(&mut self) -> io::Result<Option<Connection>> {
            match self.socket.accept() {
                Ok((stream, _)) => {
                    let pid = peer(&stream, &self.owner)?;
                    stream.set_nonblocking(true)?;
                    Ok(Some(Connection { stream, pid }))
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
                Err(error) => Err(error),
            }
        }
    }
    impl Drop for Listener { fn drop(&mut self) { if let Err(error) = std::fs::remove_file(&self.path) { if error.kind() != io::ErrorKind::NotFound { eprintln!("desktop IPC socket cleanup failed: {error}"); } } } }
    pub struct Connection { stream: UnixStream, pid: Option<u32> }
    impl Connection { pub fn peer_pid(&self) -> Option<u32> { self.pid } }
    impl Read for Connection { fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> { self.stream.read(bytes) } }
    impl Write for Connection {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> { self.stream.write(bytes) }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    fn connect_nonblocking(path: &Path) -> io::Result<UnixStream> {
        const PATH_CAPACITY: usize = if cfg!(any(target_os = "linux", target_os = "android")) { 108 } else { 104 };
        #[repr(C)]
        struct Address {
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            length: u8,
            #[cfg(any(target_os = "linux", target_os = "android"))]
            family: u16,
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            family: u8,
            path: [u8; PATH_CAPACITY],
        }
        let bytes = path.as_os_str().as_bytes();
        if bytes.len() >= PATH_CAPACITY || bytes.contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "desktop IPC home path exceeds the local socket path limit"));
        }
        let length = (2 + bytes.len() + 1) as u32;
        let mut address = Address {
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            length: length as u8,
            family: 1,
            path: [0; PATH_CAPACITY],
        };
        address.path[..bytes.len()].copy_from_slice(bytes);
        let fd = unsafe { socket(1, 1, 0) };
        if fd < 0 { return Err(io::Error::last_os_error()); }
        let stream = unsafe { UnixStream::from_raw_fd(fd) };
        if unsafe { fcntl(fd, 2, 1) } < 0 { return Err(io::Error::last_os_error()); }
        stream.set_nonblocking(true)?;
        if unsafe { connect_socket(fd, (&address as *const Address).cast(), length) } == 0 { return Ok(stream); }
        let error = io::Error::last_os_error();
        let in_progress = if cfg!(any(target_os = "linux", target_os = "android")) { 115 } else { 36 };
        if error.raw_os_error() != Some(in_progress) { return Err(error); }
        let deadline = Instant::now() + INSTANCE_IO_TIMEOUT;
        loop {
            let timeout = deadline.saturating_duration_since(Instant::now()).as_millis().min(i32::MAX as u128) as i32;
            if timeout == 0 { return Err(io::Error::new(io::ErrorKind::TimedOut, "desktop instance connect timed out")); }
            let mut descriptor = PollFd { fd, events: 4, revents: 0 };
            let ready = unsafe { poll(&mut descriptor, 1, timeout) };
            if ready == 0 { return Err(io::Error::new(io::ErrorKind::TimedOut, "desktop instance connect timed out")); }
            if ready < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted { continue; }
                return Err(error);
            }
            let mut error = 0i32;
            let mut len = std::mem::size_of::<i32>() as u32;
            let (level, option) = if cfg!(any(target_os = "linux", target_os = "android")) { (1, 4) } else { (0xffff, 0x1007) };
            if unsafe { getsockopt(fd, level, option, (&mut error as *mut i32).cast(), &mut len) } != 0 { return Err(io::Error::last_os_error()); }
            if error != 0 { return Err(io::Error::from_raw_os_error(error)); }
            return Ok(stream);
        }
    }

    pub fn connect(scope: &InstanceScope) -> io::Result<Connection> {
        private_directory(scope)?;
        let stream = connect_nonblocking(&socket_address_path(&socket_path(scope))?)?;
        let pid = peer(&stream, &scope.owner)?;
        Ok(Connection { stream, pid })
    }

    #[cfg(test)]
    #[core::prelude::v1::test]
    fn authenticates_kernel_socket_owner() {
        let (stream, _other) = UnixStream::pair().unwrap();
        let owner = current_owner().unwrap();
        let pid = peer(&stream, &owner).unwrap();
        if cfg!(any(target_os = "linux", target_os = "android")) { assert_eq!(pid, Some(std::process::id())); }
        assert_eq!(peer(&stream, &Owner(owner.0.wrapping_add(1))).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
    use std::sync::mpsc::{self, Receiver};

    #[core::prelude::v1::test]
    fn native_pr_preview_queue_preserves_unacknowledged_launches_and_reopens_after_scope_transfer() {
        let root = FixtureRoot::new();
        let inbox = Arc::new(Mutex::new(InstanceInbox::default()));
        let startup = InstanceLaunch::new(vec!["pending".into()],root.0.clone()).unwrap();
        let scope = InstanceScope::new(&root.0.join("old-home"),"canary").unwrap();
        let mut first = match acquire_single_instance_lock(scope,startup.clone(),inbox.clone()).unwrap() {
            InstanceStartup::Primary(guard) => guard,
            InstanceStartup::Forwarded => panic!("Owned queue fixture already exists"),
        };
        for _ in 1..INSTANCE_MAX_PENDING { inbox.lock().unwrap().push(InstanceLaunch::new(Vec::new(),root.0.clone()).unwrap()).unwrap(); }
        inbox.lock().unwrap().acknowledge("unrelated");
        assert_eq!(inbox.lock().unwrap().front().unwrap().id,startup.id);
        assert!(inbox.lock().unwrap().push(InstanceLaunch::new(Vec::new(),root.0.clone()).unwrap()).is_err());
        inbox.lock().unwrap().acknowledge(&startup.id);
        first.release_for_relaunch().unwrap();
        let scope = InstanceScope::new(&root.0.join("new-home"),"canary").unwrap();
        let mut second = match acquire_single_instance_lock(scope,InstanceLaunch::new(Vec::new(),root.0.clone()).unwrap(),inbox.clone()).unwrap() {
            InstanceStartup::Primary(guard) => guard,
            InstanceStartup::Forwarded => panic!("Owned replacement scope already exists"),
        };
        drop(first);
        let next = inbox.lock().unwrap().front().unwrap().id.clone();
        inbox.lock().unwrap().acknowledge(&next);
        inbox.lock().unwrap().push(InstanceLaunch::new(vec!["after-transfer".into()],root.0.clone()).unwrap()).unwrap();
        second.shutdown().unwrap();
    }

    const CHILD_ENV: &str = "KIMI_DESKTOP_INSTANCE_FIXTURE";
    const MARKER: &str = "INSTANCE_FIXTURE:";

    struct FixtureRoot(PathBuf);
    impl FixtureRoot {
        fn new() -> Self {
            let cwd = std::env::current_dir().unwrap();
            let id = InstanceLaunch::new(Vec::new(), cwd.clone()).unwrap().id;
            let root = cwd.join(".tmp").join(format!("si-{}-{}", std::process::id(), &id[..8]));
            std::fs::create_dir_all(root.parent().unwrap()).unwrap();
            std::fs::create_dir(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }
    }
    impl Drop for FixtureRoot {
        fn drop(&mut self) {
            if let Err(error) = std::fs::remove_dir_all(&self.0) {
                eprintln!("single-instance fixture cleanup failed: {error}");
            }
        }
    }

    struct OwnedFixture {
        child: Child,
        stdin: ChildStdin,
        events: Receiver<Value>,
        reader: Option<JoinHandle<()>>,
    }
    impl OwnedFixture {
        fn spawn(root: &Path, home: &str, channel: &str, mode: &str, argv: &[&str]) -> Self {
            Self::spawn_at(root, home, channel, mode, argv, root)
        }
        fn spawn_at(root: &Path, home: &str, channel: &str, mode: &str, argv: &[&str], cwd: &Path) -> Self {
            let module = module_path!().split_once("::").unwrap().1;
            let params = json!({ "home": root.join(home), "channel": channel, "mode": mode, "argv": argv });
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", &format!("{module}::single_instance_process_fixture"), "--nocapture", "--test-threads=1"])
                .current_dir(cwd).env(CHILD_ENV, params.to_string())
                .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
                .spawn().unwrap();
            let stdin = child.stdin.take().unwrap();
            let stdout = child.stdout.take().unwrap();
            let (events_tx, events) = mpsc::channel();
            let reader = thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break; };
                    let Some(event) = line.strip_prefix(MARKER) else { continue; };
                    let Ok(event) = serde_json::from_str(event) else { break; };
                    if events_tx.send(event).is_err() { break; }
                }
            });
            Self { child, stdin, events, reader: Some(reader) }
        }
        fn event(&self) -> Value {
            self.events.recv_timeout(Duration::from_secs(12)).expect("owned instance child did not report within deadline")
        }
        fn command(&mut self, command: &str) -> Value {
            writeln!(self.stdin, "{command}").unwrap();
            self.stdin.flush().unwrap();
            self.event()
        }
        fn wait(&mut self) -> ExitStatus {
            let deadline = Instant::now() + Duration::from_secs(12);
            loop {
                if let Some(status) = self.child.try_wait().unwrap() { return status; }
                assert!(Instant::now() < deadline, "owned instance child did not exit within deadline");
                thread::sleep(Duration::from_millis(10));
            }
        }
        fn stop(&mut self) {
            assert_eq!(self.command("stop")["event"], "stopped");
            assert!(self.wait().success());
        }
    }
    impl Drop for OwnedFixture {
        fn drop(&mut self) {
            if self.child.try_wait().ok().flatten().is_none() { let _ = self.child.kill(); }
            let _ = self.child.wait();
            if let Some(reader) = self.reader.take() { let _ = reader.join(); }
        }
    }

    fn emit(event: Value) {
        println!("\n{MARKER}{event}");
        std::io::stdout().flush().unwrap();
    }
    fn connect_fixture(scope: &InstanceScope) -> platform::Connection {
        let deadline = Instant::now() + INSTANCE_CONNECT_TIMEOUT;
        loop {
            match platform::connect(scope) {
                Ok(connection) => return connection,
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused)
                    && Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Err(error) => panic!("owned instance connection failed: {error}"),
            }
        }
    }
    fn forward_fixture(scope: &InstanceScope, bytes: &[u8]) -> io::Result<()> {
        let deadline = Instant::now() + INSTANCE_CONNECT_TIMEOUT;
        loop {
            match forward(scope, bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock
                    && !error.to_string().contains("rejected launch") && Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                result => return result,
            }
        }
    }

    #[core::prelude::v1::test]
    fn single_instance_process_fixture() {
        let Ok(params) = std::env::var(CHILD_ENV) else { return; };
        let params: Value = serde_json::from_str(&params).unwrap();
        let home = PathBuf::from(params["home"].as_str().unwrap());
        let scope = InstanceScope::new(&home, params["channel"].as_str().unwrap()).unwrap();
        let argv = params["argv"].as_array().unwrap().iter().map(|arg| arg.as_str().unwrap().to_string()).collect();
        let startup = InstanceLaunch::new(argv, std::env::current_dir().unwrap()).unwrap();
        let mode = params["mode"].as_str().unwrap();
        if matches!(mode, "wrong-scope" | "wrong-pid" | "oversized") {
            let mut connection = connect_fixture(&scope);
            if mode == "oversized" {
                connection.write_all(&((INSTANCE_MAX_FRAME + 1) as u32).to_le_bytes()).unwrap();
            } else {
                let mut value: Value = serde_json::from_slice(&startup.encode(&scope.key).unwrap()).unwrap();
                if mode == "wrong-scope" { value["scope"] = json!("another-home-or-channel"); }
                else { value["pid"] = json!(std::process::id() as u64 + 1); }
                write_frame(&mut connection, &serde_json::to_vec(&value).unwrap(), None).unwrap();
            }
            let reply = read_frame(&mut connection, 1024, None).unwrap();
            let _ = write_frame(&mut connection, b"received", None);
            emit(json!({ "event": "reply", "reply": serde_json::from_slice::<Value>(&reply).unwrap() }));
            return;
        }
        if mode == "duplicate" {
            let bytes = startup.encode(&scope.key).unwrap();
            forward_fixture(&scope, &bytes).unwrap();
            forward_fixture(&scope, &bytes).unwrap();
            emit(json!({ "event": "duplicate-accepted", "id": startup.id }));
            return;
        }
        if mode == "probe-closing" {
            assert!(platform::try_own(&scope).unwrap().is_none());
            let error = forward_fixture(&scope, &startup.encode(&scope.key).unwrap()).unwrap_err();
            emit(json!({ "event": "closed", "kind": format!("{:?}", error.kind()) }));
            return;
        }
        if mode == "burst" {
            for sent in 0..INSTANCE_MAX_PENDING + 1 {
                let request = InstanceLaunch::new(vec!["fixture".into(), format!("--request={sent}")], startup.cwd.clone()).unwrap();
                if let Err(error) = forward_fixture(&scope, &request.encode(&scope.key).unwrap()) {
                    emit(json!({ "event": "backpressure", "sent": sent, "kind": format!("{:?}", error.kind()) }));
                    return;
                }
            }
            panic!("unready primary did not bound its launch queue");
        }
        let inbox = Arc::new(Mutex::new(InstanceInbox::default()));
        let mut guard = match acquire_single_instance_lock(scope, startup, inbox.clone()).unwrap() {
            InstanceStartup::Primary(guard) => guard,
            InstanceStartup::Forwarded => { emit(json!({ "event": "forwarded" })); return; }
        };
        emit(json!({ "event": "primary", "pid": std::process::id() }));
        for command in std::io::stdin().lock().lines() {
            match command.unwrap().as_str() {
                "drain" => {
                    let mut inbox = inbox.lock().unwrap();
                    let mut requests = Vec::new();
                    while let Some(request) = inbox.pop() {
                        requests.push(json!({ "id": request.id, "argv": request.argv, "cwd": request.cwd, "focus": request.focus }));
                    }
                    emit(json!({ "event": "drained", "requests": requests, "focus": inbox.take_focus() }));
                }
                "stop-accepting" => { guard.stop_accepting().unwrap(); emit(json!({ "event": "closing" })); }
                "stop" => { guard.shutdown().unwrap(); emit(json!({ "event": "stopped" })); return; }
                "crash" => { emit(json!({ "event": "crashing" })); std::process::exit(23); }
                command => panic!("unknown instance fixture command: {command}"),
            }
        }
        panic!("owned primary stdin closed before stop");
    }

    fn assert_forwarded(root: &Path, argv: &[&str]) {
        let mut secondary = OwnedFixture::spawn(root, "home", "stable", "forward", argv);
        assert_eq!(secondary.event()["event"], "forwarded");
        assert!(secondary.wait().success());
    }

    #[core::prelude::v1::test]
    fn processes_forward_launches_and_queue_until_ready() {
        let root = FixtureRoot::new();
        let mut primary = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(primary.event()["event"], "primary");
        assert_forwarded(&root.0, &["fixture"]);
        assert_forwarded(&root.0, &["fixture", "--new-chat", "--workspace=项目 workspace"]);
        assert_forwarded(&root.0, &["fixture", "kimi-code://sessions/session-123"]);
        assert_forwarded(&root.0, &["fixture", "kimi-code://settings/agent"]);
        let caller_dir = root.0.join("caller 工作区");
        std::fs::create_dir(&caller_dir).unwrap();
        let mut caller = OwnedFixture::spawn_at(&root.0, "home", "stable", "forward",
            &["fixture", "--workspace=relative-project"], &caller_dir);
        assert_eq!(caller.event()["event"], "forwarded");
        assert!(caller.wait().success());
        let drained = primary.command("drain");
        let requests = drained["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 6);
        assert_eq!(requests[0]["argv"], json!(["fixture"]));
        assert_eq!(requests[0]["focus"], false);
        assert_eq!(requests[1]["argv"], json!(["fixture"]));
        assert_eq!(requests[1]["focus"], true);
        assert_eq!(requests[2]["argv"], json!(["fixture", "--new-chat", "--workspace=项目 workspace"]));
        assert_eq!(requests[3]["argv"][1], "kimi-code://sessions/session-123");
        assert_eq!(requests[4]["argv"][1], "kimi-code://settings/agent");
        for request in &requests[..5] {
            assert_eq!(Path::new(request["cwd"].as_str().unwrap()).canonicalize().unwrap(), root.0);
        }
        assert_eq!(requests[5]["argv"][1], "--workspace=relative-project");
        assert_eq!(Path::new(requests[5]["cwd"].as_str().unwrap()).canonicalize().unwrap(), caller_dir.canonicalize().unwrap());
        assert_eq!(drained["focus"], true);
        assert_eq!(primary.command("drain")["focus"], false);
        primary.stop();
    }

    #[core::prelude::v1::test]
    fn processes_isolate_home_channel_and_release_on_exit() {
        let root = FixtureRoot::new();
        let mut primary = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(primary.event()["event"], "primary");
        let mut channel = OwnedFixture::spawn(&root.0, "home", "canary", "owner", &["fixture"]);
        assert_eq!(channel.event()["event"], "primary");
        let mut home = OwnedFixture::spawn(&root.0, "another-home", "stable", "owner", &["fixture"]);
        assert_eq!(home.event()["event"], "primary");
        assert_forwarded(&root.0, &["fixture", "--new-chat"]);
        assert_eq!(primary.command("drain")["requests"].as_array().unwrap().len(), 2);
        assert_eq!(channel.command("drain")["requests"].as_array().unwrap().len(), 1);
        assert_eq!(home.command("drain")["requests"].as_array().unwrap().len(), 1);
        primary.stop();
        let mut restarted = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(restarted.event()["event"], "primary");
        restarted.stop();
        channel.stop();
        home.stop();
    }

    #[core::prelude::v1::test]
    fn processes_stop_accepting_before_releasing_ownership() {
        let root = FixtureRoot::new();
        let mut primary = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(primary.event()["event"], "primary");
        assert_eq!(primary.command("stop-accepting")["event"], "closing");
        let mut rejected = OwnedFixture::spawn(&root.0, "home", "stable", "probe-closing", &["fixture", "--new-chat"]);
        assert_eq!(rejected.event()["event"], "closed");
        assert!(rejected.wait().success());
        primary.stop();
        let mut restarted = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(restarted.event()["event"], "primary");
        restarted.stop();
    }

    #[core::prelude::v1::test]
    fn processes_racing_starts_elect_exactly_one_primary() {
        let root = FixtureRoot::new();
        let mut first = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["first", "--new-chat"]);
        let mut second = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["second", "--workspace=project"]);
        let first_event = first.event();
        let second_event = second.event();
        let (primary, forwarded) = if first_event["event"] == "primary" {
            assert_eq!(second_event["event"], "forwarded");
            (&mut first, &mut second)
        } else {
            assert_eq!(first_event["event"], "forwarded");
            assert_eq!(second_event["event"], "primary");
            (&mut second, &mut first)
        };
        assert!(forwarded.wait().success());
        let drained = primary.command("drain");
        let requests = drained["requests"].as_array().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["focus"], false);
        assert_eq!(requests[1]["focus"], true);
        assert_ne!(requests[0]["argv"][0], requests[1]["argv"][0]);
        primary.stop();
    }

    #[core::prelude::v1::test]
    fn processes_recover_after_primary_crash() {
        let root = FixtureRoot::new();
        let mut primary = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(primary.event()["event"], "primary");
        assert_eq!(primary.command("crash")["event"], "crashing");
        assert_eq!(primary.wait().code(), Some(23));
        let mut recovered = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(recovered.event()["event"], "primary");
        assert_forwarded(&root.0, &["fixture"]);
        assert_eq!(recovered.command("drain")["requests"].as_array().unwrap().len(), 2);
        recovered.stop();
    }

    #[core::prelude::v1::test]
    fn processes_reject_invalid_frames_deduplicate_and_bound_pending_requests() {
        let root = FixtureRoot::new();
        let mut primary = OwnedFixture::spawn(&root.0, "home", "stable", "owner", &["fixture"]);
        assert_eq!(primary.event()["event"], "primary");
        let mut invalid_modes = vec!["wrong-scope", "oversized"];
        if cfg!(any(windows, target_os = "linux", target_os = "android")) { invalid_modes.push("wrong-pid"); }
        for mode in invalid_modes {
            let mut invalid = OwnedFixture::spawn(&root.0, "home", "stable", mode, &["fixture"]);
            assert_eq!(invalid.event()["reply"]["ok"], false);
            assert!(invalid.wait().success());
        }
        let mut duplicate = OwnedFixture::spawn(&root.0, "home", "stable", "duplicate", &["fixture", "--new-chat"]);
        let accepted = duplicate.event();
        assert_eq!(accepted["event"], "duplicate-accepted");
        assert!(duplicate.wait().success());
        let drained = primary.command("drain");
        assert_eq!(drained["requests"].as_array().unwrap().len(), 2);
        assert_eq!(drained["requests"][1]["id"], accepted["id"]);
        let mut burst = OwnedFixture::spawn(&root.0, "home", "stable", "burst", &["fixture"]);
        let rejected = burst.event();
        assert_eq!(rejected["event"], "backpressure");
        assert_eq!(rejected["sent"], INSTANCE_MAX_PENDING);
        assert_eq!(rejected["kind"], "WouldBlock");
        assert!(burst.wait().success());
        assert_eq!(primary.command("drain")["requests"].as_array().unwrap().len(), INSTANCE_MAX_PENDING);
        assert_forwarded(&root.0, &["fixture", "--new-chat"]);
        assert_eq!(primary.command("drain")["requests"].as_array().unwrap().len(), 1);
        primary.stop();
    }

    #[core::prelude::v1::test]
    fn inbox_bounds_total_bytes_and_closed_state() {
        let root = FixtureRoot::new();
        let mut inbox = InstanceInbox::default();
        let argv = vec!["x".repeat(16_000); 3];
        let request = InstanceLaunch::new(argv.clone(), root.0.clone()).unwrap();
        inbox.push(request.clone()).unwrap();
        inbox.push(request).unwrap();
        assert_eq!(inbox.pending.len(), 1);
        loop {
            match inbox.push(InstanceLaunch::new(argv.clone(), root.0.clone()).unwrap()) {
                Ok(()) => {}
                Err(error) => { assert_eq!(error.kind(), io::ErrorKind::WouldBlock); break; }
            }
        }
        assert!(inbox.pending.len() < INSTANCE_MAX_PENDING);
        assert!(inbox.bytes <= INSTANCE_MAX_PENDING_BYTES);
        while inbox.pop().is_some() {}
        assert_eq!(inbox.bytes, 0);
        inbox.closed = true;
        assert_eq!(inbox.push(InstanceLaunch::new(Vec::new(), root.0.clone()).unwrap()).unwrap_err().kind(), io::ErrorKind::NotConnected);
    }

    #[core::prelude::v1::test]
    fn scope_keys_follow_canonical_home_and_release_channel() {
        let root = FixtureRoot::new();
        let home = root.0.join("home");
        let stable = InstanceScope::new(&home, "stable").unwrap();
        assert_eq!(stable.key, InstanceScope::new(&home.join("."), "stable").unwrap().key);
        assert_ne!(stable.key, InstanceScope::new(&home, "canary").unwrap().key);
        assert_ne!(stable.key, InstanceScope::new(&root.0.join("another-home"), "stable").unwrap().key);
        assert!(InstanceScope::new(&home, "../invalid").is_err());
    }

    #[core::prelude::v1::test]
    fn launch_frames_reject_invalid_arguments_and_scope() {
        let root = FixtureRoot::new();
        assert!(InstanceLaunch::new(vec!["x".repeat(16 * 1024 + 1)], root.0.clone()).is_err());
        assert!(InstanceLaunch::new(vec!["fixture".into(); 129], root.0.clone()).is_err());
        assert!(InstanceLaunch::new(vec!["bad\0argument".into()], root.0.clone()).is_err());
        assert!(InstanceLaunch::new(Vec::new(), PathBuf::from("relative")).is_err());
        let request = InstanceLaunch::new(vec!["fixture".into()], root.0.clone()).unwrap();
        let frame = request.encode("scope").unwrap();
        assert!(InstanceLaunch::decode(&frame, "another-scope", Some(std::process::id())).is_err());
        assert!(InstanceLaunch::decode(&frame, "scope", Some(std::process::id() + 1)).is_err());
        assert_eq!(InstanceLaunch::decode(&frame, "scope", Some(std::process::id())).unwrap().argv, request.argv);
        assert!(read_frame(&mut std::io::Cursor::new(((INSTANCE_MAX_FRAME + 1) as u32).to_le_bytes()), INSTANCE_MAX_FRAME, None).is_err());
    }
}
