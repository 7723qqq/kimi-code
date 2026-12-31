use crate::prelude::*;
use super::browser_data::{self as data, BrowserFileSystem, BrowserFileStats, FileProbe, FileStatKind, FileStatResult, FsError};
use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::{self, Receiver};
use std::time::Instant;

pub const FILE_JOB_SWITCH: &str = "--kimi-browser-file-job";
const FILE_JOB_LIMIT: usize = 8;
const BACKGROUND_JOB_LIMIT: usize = 2;
const FILE_JOB_QUEUE_LIMIT: usize = 256;

struct QueuedJob {
    key: String,
    request: Value,
    budget: Duration,
    background: bool,
}

struct RunningJob {
    receive: Receiver<Result<Value, String>>,
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    background: bool,
    write: bool,
}

#[derive(Default)]
pub struct NativeFileJobs {
    queue: VecDeque<QueuedJob>,
    running: HashMap<String, RunningJob>,
    ready: HashMap<String, (Instant, Result<Value, String>, bool)>,
    closed: bool,
}

impl NativeFileJobs {
    pub fn request(&mut self, key: &str, request: Value, budget: Duration, background: bool) -> bool {
        if self.running.contains_key(key) || self.ready.contains_key(key) || self.queue.iter().any(|job| job.key == key) { return true; }
        if self.closed || self.queue.len() + self.running.len() + self.ready.len() >= FILE_JOB_QUEUE_LIMIT { return false; }
        let request = super::native_file_transactions::prepare_request(request);
        let job = QueuedJob { key: key.to_string(), request, budget, background };
        if background { self.queue.push_back(job); } else { self.queue.push_front(job); }
        self.poll();
        true
    }

    pub fn take(&mut self, key: &str) -> Option<Result<Value, String>> {
        self.poll();
        self.ready.remove(key).map(|(_, result, _)| result)
    }

    pub fn cancel_queued(&mut self, key: &str) -> bool {
        let before = self.queue.len();
        self.queue.retain(|job| job.key != key);
        self.queue.len() != before
    }

    pub fn contains(&self, key: &str) -> bool {
        self.running.contains_key(key) || self.ready.contains_key(key) || self.queue.iter().any(|job| job.key == key)
    }

    pub fn poll(&mut self) {
        let finished: Vec<_> = self.running.iter().filter_map(|(key, job)| {
            if !job.thread.as_ref().is_some_and(|thread| thread.is_finished()) { return None; }
            match job.receive.try_recv() {
                Ok(result) => Some((key.clone(), result)),
                Err(mpsc::TryRecvError::Disconnected) => Some((key.clone(), Err("Browser file worker disconnected".to_string()))),
                Err(mpsc::TryRecvError::Empty) => None,
            }
        }).collect();
        for (key, result) in finished {
            if let Some(mut job) = self.running.remove(&key) {
                if let Some(thread) = job.thread.take() { let _ = thread.join(); }
                self.ready.insert(key, (Instant::now(), result, job.write));
            }
        }
        self.ready.retain(|_, (at, _, write)| *write || at.elapsed() < Duration::from_secs(120));
        loop {
            if self.running.len() >= FILE_JOB_LIMIT { break; }
            let background_count = self.running.values().filter(|job| job.background).count();
            let Some(index) = self.queue.iter().position(|job| !job.background || background_count < BACKGROUND_JOB_LIMIT) else { break; };
            let job = self.queue.remove(index).unwrap();
            let cancel = Arc::new(AtomicBool::new(false));
            let stopped = cancel.clone();
            let (send, receive) = mpsc::sync_channel(1);
            let write = super::native_file_transactions::is_write(&job.request);
            let thread = std::thread::spawn(move || { let result = run_file_process(job.request, job.budget, stopped); let _ = send.send(result); });
            self.running.insert(job.key, RunningJob { receive, cancel, thread: Some(thread), background: job.background, write });
        }
    }

    pub fn shutdown(&mut self) {
        self.closed = true;
        for job in self.queue.drain(..) {
            if super::native_file_transactions::is_write(&job.request) { self.ready.insert(job.key, (Instant::now(), Err("Browser write cancelled before execution during shutdown".to_string()), true)); }
        }
        self.ready.retain(|_, (_, _, write)| *write);
        for job in self.running.values() { job.cancel.store(true, Ordering::SeqCst); }
        for (key, mut job) in self.running.drain() {
            if let Some(thread) = job.thread.take() { let _ = thread.join(); }
            if job.write {
                let result = job.receive.try_recv().unwrap_or_else(|_| Err("Browser write worker disconnected; journal retained".to_string()));
                self.ready.insert(key, (Instant::now(), result, true));
            }
        }
    }

    pub fn take_unconsumed_writes(&mut self) -> Vec<(String, Result<Value, String>)> {
        let keys = self.ready.iter().filter(|(_, (_, _, write))| *write).map(|(key, _)| key.clone()).collect::<Vec<_>>();
        keys.into_iter().filter_map(|key| self.ready.remove(&key).map(|(_, result, _)| (key, result))).collect()
    }

    pub fn counts(&self) -> (usize, usize) { (self.running.len(), self.queue.len()) }
}

impl Drop for NativeFileJobs { fn drop(&mut self) { self.shutdown(); } }

fn run_file_process(request: Value, budget: Duration, cancel: Arc<AtomicBool>) -> Result<Value, String> {
    let result = run_file_process_once(&request, budget, cancel);
    if matches!(request["operation"].as_str(), Some("reserve" | "move" | "access")) && request.get("transactionId").is_some() && (result.is_err() || result.as_ref().is_ok_and(|value| value.get("error").is_some())) {
        let recovery = json!({ "operation": "transaction-recover", "transactionRoot": request["transactionRoot"], "transactionId": request["transactionId"] });
        match run_file_process_once(&recovery, Duration::from_secs(3), Arc::new(AtomicBool::new(false))) {
            Ok(value) if value.get("value").is_some_and(|value| !value.is_null()) => return Ok(value),
            Ok(value) if value.get("error").is_some() => return Err(format!("Browser write failed; transaction recovery: {}", value["error"])),
            Err(error) => return Err(format!("Browser write interrupted; transaction journal retained: {error}")),
            _ => {},
        }
    }
    result
}

fn run_file_process_once(request: &Value, budget: Duration, cancel: Arc<AtomicBool>) -> Result<Value, String> {
    let input = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
    if input.len() > 128 * 1024 { return Err("Browser file job input limit exceeded".to_string()); }
    let mut command = Command::new(std::env::current_exe().map_err(|error| error.to_string())?);
    command.arg(FILE_JOB_SWITCH).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let io = std::thread::spawn(move || -> Result<Vec<u8>, String> {
        let mut stdin = stdin.ok_or("Browser file worker has no input")?;
        stdin.write_all(&input).map_err(|error| error.to_string())?;
        drop(stdin);
        let mut bytes = Vec::new();
        stdout.ok_or("Browser file worker has no output")?.take(128 * 1024 + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
        if bytes.len() > 128 * 1024 { return Err("Browser file job output limit exceeded".to_string()); }
        Ok(bytes)
    });
    let started = Instant::now();
    let outcome = loop {
        match child.try_wait() {
            Ok(Some(status)) => break if status.success() { Ok(()) } else { Err("Browser file worker failed".to_string()) },
            Ok(None) => {}
            Err(error) => { let _ = child.kill(); let _ = child.wait(); break Err(error.to_string()); }
        }
        if cancel.load(Ordering::SeqCst) || started.elapsed() >= budget {
            let _ = child.kill();
            let _ = child.wait();
            break Err(if cancel.load(Ordering::SeqCst) { "Browser file job cancelled" } else { "Browser file job timed out" }.to_string());
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let bytes = io.join().map_err(|_| "Browser file worker IO thread failed".to_string())?;
    outcome?;
    serde_json::from_slice(&bytes?).map_err(|_| "Browser file worker returned invalid data".to_string())
}

pub fn run_file_job_entry() -> std::process::ExitCode {
    let mut bytes = Vec::new();
    let result = std::io::stdin().take(128 * 1024).read_to_end(&mut bytes).map_err(|error| error.to_string())
        .and_then(|_| serde_json::from_slice(&bytes).map_err(|_| "Invalid browser file job".to_string()))
        .and_then(|request| execute_file_job(&request));
    let output = match result { Ok(value) => json!({ "value": value }), Err(error) => json!({ "error": error }) };
    match serde_json::to_writer(std::io::stdout(), &output) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

pub fn file_job_value(value: Result<Value, String>) -> Result<Value, String> {
    let value = value?;
    if let Some(error) = value.get("error").and_then(Value::as_str) { return Err(error.to_string()); }
    value.get("value").cloned().ok_or_else(|| "Browser file job result missing".to_string())
}

fn field<'a>(request: &'a Value, key: &str) -> Result<&'a str, String> {
    request.get(key).and_then(Value::as_str).filter(|value| !value.is_empty() && !value.contains('\0') && value.encode_utf16().count() <= 32767).ok_or_else(|| format!("Invalid browser file job {key}"))
}

fn execute_file_job(request: &Value) -> Result<Value, String> {
    if request.get("transactionId").is_some() && matches!(request["operation"].as_str(), Some("reserve" | "move" | "access")) {
        return super::native_file_transactions::execute(request);
    }
    match request.get("operation").and_then(Value::as_str).unwrap_or("") {
        "transaction-ack" => super::native_file_transactions::acknowledge(request),
        "transaction-recover" if request.get("transactionId").is_some() => super::native_file_transactions::recover_one(request),
        "transaction-recover" => super::native_file_transactions::recover_all(Path::new(field(request, "transactionRoot")?)),
        "probe" => {
            let path = field(request, "path")?;
            let shared = data::FileCheckShared::default();
            let mut fs = data::RealBrowserFileSystem;
            let result = if request["identity"] == true { data::identity_probe(&shared, path, &mut fs) } else { data::background_stat_probe(&shared, path, &mut fs) };
            Ok(probe_to_value(&result))
        }
        "access" | "reserve" | "move" => Err("Browser write job requires a registered transaction".to_string()),
        "destination" => {
            let path = field(request, "path")?;
            if !Path::new(path).is_absolute() { return Err("Browser download destination must be absolute".to_string()); }
            match std::fs::symlink_metadata(path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err("Unsafe browser download destination".to_string()),
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
                Ok(_) => {
                    let identity = data::identity_probe(&data::FileCheckShared::default(), path, &mut data::RealBrowserFileSystem);
                    if !matches!(&identity, FileStatResult::Probe(probe) if probe.stats.isFile()) { return Err("Browser download destination identity unavailable".to_string()); }
                    Ok(json!({ "path": path, "targetIdentity": probe_to_value(&identity) }))
                },
                Err(_) => Ok(json!({ "path": path })),
            }
        }
        "cleanup" => {
            let path = field(request, "path")?;
            match std::fs::symlink_metadata(path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Value::Null),
                Err(error) => Err(error.to_string()),
                Ok(_) => {
                    let stats = data::RealBrowserFileSystem.lstat(path).map_err(|_| "Could not identify download partial".to_string())?;
                    let expected = value_to_probe(&request["identity"])?;
                    let FileStatResult::Probe(expected) = expected else { return Err("Download partial identity unavailable".to_string()); };
                    if !stats.isFile() || stats.dev != expected.stats.dev || stats.ino != expected.stats.ino || stats.ctimeMs != expected.stats.ctimeMs { return Err("Download partial identity changed".to_string()); }
                    if request["emptyOnly"] == true && stats.size != 0.0 { return Ok(Value::Null); }
                    std::fs::remove_file(path).map_err(|error| error.to_string())?;
                    Ok(Value::Null)
                }
            }
        }
        "downloads-directory" => system_downloads_directory().map(Value::String),
        _ => Err("Unknown browser file job operation".to_string()),
    }
}

pub fn probe_to_value(result: &FileStatResult) -> Value {
    match result {
        FileStatResult::Error(error) => json!({ "errorCode": error.code }),
        FileStatResult::Probe(probe) => json!({ "stats": stats_to_value(&probe.stats), "link": probe.link.as_ref().map(stats_to_value), "real": probe.real }),
    }
}

fn stats_to_value(stats: &BrowserFileStats) -> Value {
    json!({ "kind": match stats.kind { FileStatKind::File => "file", FileStatKind::Directory => "directory", FileStatKind::Symlink => "symlink", FileStatKind::Other => "other" },
        "dev": stats.dev, "ino": stats.ino, "mode": stats.mode, "size": stats.size, "mtime": stats.mtimeMs, "ctime": stats.ctimeMs })
}

fn value_to_stats(value: &Value) -> Result<BrowserFileStats, String> {
    let number = |key| value.get(key).and_then(Value::as_f64).ok_or_else(|| "Invalid browser file identity".to_string());
    let kind = match value["kind"].as_str() { Some("file") => FileStatKind::File, Some("directory") => FileStatKind::Directory, Some("symlink") => FileStatKind::Symlink, Some("other") => FileStatKind::Other, _ => return Err("Invalid browser file kind".to_string()) };
    Ok(BrowserFileStats { kind, dev: number("dev")?, ino: number("ino")?, mode: value["mode"].as_u64().ok_or("Invalid browser file mode")? as u32,
        size: number("size")?, mtimeMs: number("mtime")?, ctimeMs: number("ctime")? })
}

pub fn value_to_probe(value: &Value) -> Result<FileStatResult, String> {
    if value.get("errorCode").is_some() { return Ok(FileStatResult::Error(FsError { code: value["errorCode"].as_str().map(str::to_string) })); }
    let stats = value_to_stats(&value["stats"])?;
    let link = value.get("link").filter(|value| !value.is_null()).map(value_to_stats).transpose()?;
    Ok(FileStatResult::Probe(FileProbe { stats, link, real: value["real"].as_str().map(str::to_string) }))
}

pub fn system_downloads_directory() -> Result<String, String> {
    #[cfg(windows)]
    {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        let path = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) }.map_err(|error| error.to_string())?;
        let text = unsafe { path.to_string() }.map_err(|error| error.to_string());
        unsafe { CoTaskMemFree(Some(path.0 as *const _)); }
        text
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask};
        let urls = NSFileManager::defaultManager().URLsForDirectory_inDomains(NSSearchPathDirectory::DownloadsDirectory, NSSearchPathDomainMask::UserDomainMask);
        urls.firstObject().and_then(|url| url.path()).map(|path| path.to_string()).ok_or_else(|| "System downloads directory is unavailable".to_string())
    }
    #[cfg(target_os = "linux")]
    { glib::user_special_dir(glib::UserDirectory::Downloads).map(|path| path.to_string_lossy().to_string()).ok_or_else(|| "System downloads directory is unavailable".to_string()) }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    { Err("System downloads directory is unavailable".to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Files(PathBuf);
    impl Files {
        fn new() -> Self {
            let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-browser-file-tests").join(uuid_v4_string());
            std::fs::create_dir_all(&path).unwrap();
            Self(path.canonicalize().unwrap())
        }
        fn path(&self, name: &str) -> String { self.0.join(name).to_str().unwrap().to_string() }
        fn write_request(&self, mut request: Value) -> Value {
            request["transactionId"] = json!(uuid_v4_string());
            request["transactionRoot"] = json!(self.0.join("journals"));
            request
        }
    }
    impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[core::prelude::v1::test]
    fn worker_probes_real_file_identity_and_missing_paths() {
        let files = Files::new();
        let path = files.path("probe.bin");
        std::fs::write(&path, b"fixture bytes").unwrap();
        let probe = execute_file_job(&json!({ "operation": "probe", "path": path, "identity": true })).unwrap();
        let decoded = value_to_probe(&probe).unwrap();
        assert_eq!(data::file_exists(Some(&decoded)), Some(true));
        let FileStatResult::Probe(before) = decoded else { panic!("expected identity") };
        assert!(data::same_file(&before, Some(&value_to_probe(&probe).unwrap())));
        assert_ne!(before.stats.ino, 0.0);
        assert!(before.link.is_some());
        assert!(before.real.is_some());
        let missing = execute_file_job(&json!({ "operation": "probe", "path": files.path("missing.bin"), "identity": false })).unwrap();
        assert_eq!(data::file_exists(Some(&value_to_probe(&missing).unwrap())), Some(false));
    }

    #[core::prelude::v1::test]
    fn reservation_worker_uses_unique_paths_and_cleans_only_its_empty_file() {
        let files = Files::new();
        let request = json!({ "operation": "reserve", "directory": files.0, "filename": "../report.zip" });
        let first = execute_file_job(&files.write_request(request.clone())).unwrap();
        let second = execute_file_job(&files.write_request(request)).unwrap();
        assert_ne!(first["path"], second["path"]);
        assert!(second["path"].as_str().unwrap().ends_with("report (1).zip"));
        execute_file_job(&json!({ "operation": "cleanup", "path": first["path"], "identity": first["identity"], "emptyOnly": true })).unwrap();
        assert!(!Path::new(first["path"].as_str().unwrap()).exists());
        let path = second["path"].as_str().unwrap();
        std::fs::write(path, b"download content").unwrap();
        let _ = execute_file_job(&json!({ "operation": "cleanup", "path": path, "identity": second["identity"], "emptyOnly": true }));
        assert_eq!(std::fs::read(path).unwrap(), b"download content");
    }

    #[core::prelude::v1::test]
    fn cleanup_worker_rejects_a_replaced_reservation() {
        let files = Files::new();
        let reserved = execute_file_job(&files.write_request(json!({ "operation": "reserve", "directory": files.0, "filename": "reserved.bin" }))).unwrap();
        let path = reserved["path"].as_str().unwrap();
        let replacement = files.path("replacement.bin");
        std::fs::write(&replacement, b"replacement bytes").unwrap();
        std::fs::rename(&replacement, path).unwrap();
        assert!(execute_file_job(&json!({ "operation": "cleanup", "path": path, "identity": reserved["identity"] })).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"replacement bytes");
    }

    #[core::prelude::v1::test]
    fn same_volume_move_transfers_the_real_file() {
        let files = Files::new();
        let source = files.path("source.bin");
        let target = files.path("target.bin");
        std::fs::write(&source, b"download bytes").unwrap();
        let result = execute_file_job(&files.write_request(json!({ "operation": "move", "source": source, "target": target }))).unwrap();
        assert_eq!(result["path"], target);
        assert!(!Path::new(&source).exists());
        assert_eq!(std::fs::read(&target).unwrap(), b"download bytes");
    }

    #[core::prelude::v1::test]
    fn committed_write_results_survive_shutdown_before_consumption() {
        let mut jobs = NativeFileJobs::default();
        jobs.ready.insert("move:record".to_string(), (Instant::now(), Ok(json!({ "value": { "path": "committed-target", "downloadId": "record" } })), true));
        jobs.ready.insert("probe".to_string(), (Instant::now(), Ok(Value::Null), false));
        jobs.shutdown();
        let committed = file_job_value(jobs.take("move:record").unwrap()).unwrap();
        assert_eq!(committed["path"], "committed-target");
        assert_eq!(committed["downloadId"], "record");
        assert!(jobs.take("probe").is_none());
    }

    #[core::prelude::v1::test]
    fn write_results_do_not_expire_before_the_consumer_acknowledges_them() {
        let mut jobs = NativeFileJobs::default();
        let expired = Instant::now() - Duration::from_secs(121);
        jobs.ready.insert("reserve".to_string(), (expired, Ok(json!({ "value": { "transactionId": "durable-id" } })), true));
        jobs.ready.insert("probe".to_string(), (expired, Ok(Value::Null), false));
        jobs.poll();
        assert!(jobs.contains("reserve"));
        assert!(!jobs.contains("probe"));
        assert_eq!(file_job_value(jobs.take("reserve").unwrap()).unwrap()["transactionId"], "durable-id");
    }

    #[core::prelude::v1::test]
    fn destination_validation_captures_identity_without_creating_a_missing_file() {
        let files = Files::new();
        let missing = files.path("missing.bin");
        let destination = execute_file_job(&json!({ "operation": "destination", "path": missing })).unwrap();
        assert!(destination.get("targetIdentity").is_none());
        assert!(!Path::new(&missing).exists());
        let existing = files.path("existing.bin");
        std::fs::write(&existing, b"keep bytes").unwrap();
        let destination = execute_file_job(&json!({ "operation": "destination", "path": existing })).unwrap();
        assert!(matches!(value_to_probe(&destination["targetIdentity"]).unwrap(), FileStatResult::Probe(_)));
        assert_eq!(std::fs::read(existing).unwrap(), b"keep bytes");
    }

    #[core::prelude::v1::test]
    fn file_job_fields_and_response_schema_fail_closed() {
        for path in ["", "relative.bin", "bad\0path"] { assert!(execute_file_job(&json!({ "operation": "destination", "path": path })).is_err()); }
        assert!(execute_file_job(&json!({ "operation": "unknown" })).is_err());
        assert!(value_to_probe(&json!({ "stats": { "kind": "file" } })).is_err());
        assert!(file_job_value(Ok(json!({ "error": "denied" }))).is_err());
        assert!(file_job_value(Ok(json!({}))).is_err());
    }

    #[core::prelude::v1::test]
    fn queued_jobs_are_bounded_deduplicated_and_released_without_starting() {
        let mut jobs = NativeFileJobs::default();
        for index in 0..FILE_JOB_QUEUE_LIMIT { jobs.queue.push_back(QueuedJob { key: format!("queued-{index}"), request: Value::Null, budget: Duration::from_millis(1), background: true }); }
        assert!(!jobs.request("overflow", Value::Null, Duration::from_millis(1), false));
        assert!(jobs.request("queued-0", Value::Null, Duration::from_millis(1), false));
        assert_eq!(jobs.counts(), (0, FILE_JOB_QUEUE_LIMIT));
        assert!(jobs.cancel_queued("queued-0"));
        assert!(!jobs.contains("queued-0"));
        jobs.shutdown();
        assert_eq!(jobs.counts(), (0, 0));
    }
}
