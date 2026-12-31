use super::*;
use std::sync::mpsc::{self, Receiver, SyncSender};

pub(super) struct Archive { pub metadata: Value, pub payload: Vec<u8> }
#[derive(Clone)]
pub(super) struct ArchiveSummary { pub metadata: Value, pub resume_data: bool, pub payload_present: bool }
#[derive(Clone, Copy)]
enum Operation { Save, Load, Remove, Unlink, Reconcile }
enum Request { Save(String, u64, Archive), Load(String), Remove(String), Unlink(String, PathBuf), Reconcile(String, std::collections::HashSet<String>) }
struct ReconcileReport { catalog: Vec<(String, ArchiveSummary)>, warnings: Vec<(String, String)> }
enum Response { Saved(u64, ArchiveSummary), Loaded(Archive, ArchiveSummary), Removed(Option<String>), Unlinked, Reconciled(ReconcileReport) }
const ARCHIVE_CAPACITY: usize = NATIVE_DOWNLOAD_LIMIT * 4;
pub(super) struct PrivateFiles {
    send: Option<SyncSender<Request>>,
    receive: Receiver<(String, Operation, Result<Response, String>)>,
    ready: HashMap<String, Result<Option<Archive>, String>>,
    pending: std::collections::HashSet<String>,
    catalog: HashMap<String, ArchiveSummary>,
    persisted: HashMap<String, u64>,
    save_errors: HashMap<String, String>,
    revision: u64,
    deferred: HashMap<String, VecDeque<Request>>,
    thread: Option<std::thread::JoinHandle<()>>,
    reconciled: bool,
    reconciling: bool,
    reconcile_failure: Option<String>,
}

fn valid_id(id: &str) -> bool { !id.is_empty() && id.len() <= 128 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') }
pub(super) fn root() -> PathBuf { kimi_home().join("browser").join("download-private") }

impl Default for PrivateFiles { fn default() -> Self { Self::new(root()) } }

impl PrivateFiles {
    fn new(root: PathBuf) -> Self {
        let (send, requests) = mpsc::sync_channel::<Request>(ARCHIVE_CAPACITY);
        let (results, receive) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            for request in requests {
                let (id, operation, result) = match request {
                    Request::Save(id, revision, mut archive) => {
                        let result = (|| {
                            if archive.metadata["complete"] == true {
                                let path = archive.metadata["payload"].as_str().map(PathBuf::from).ok_or("Completed native download payload path is missing")?;
                                if !valid_payload(&root, &path) { return Err("Invalid completed native download payload path".to_string()); }
                                let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
                                if !metadata.is_file() || metadata.file_type().is_symlink() { return Err("Unsafe completed native download payload".to_string()); }
                                archive.metadata["payloadLength"] = json!(metadata.len());
                            }
                            let summary = archive_summary(&root, &archive);
                            save(&root, &id, archive).map(|_| Response::Saved(revision, summary))
                        })();
                        (id, Operation::Save, result)
                    },
                    Request::Load(id) => { let result = load(&root, &id).map(|archive| { let summary = archive_summary(&root, &archive); Response::Loaded(archive, summary) }); (id, Operation::Load, result) },
                    Request::Remove(id) => { let result = remove(&root, &id).map(Response::Removed); (id, Operation::Remove, result) },
                    Request::Unlink(id, path) => { let result = unlink_payload(&root, &path).map(|_| Response::Unlinked); (id, Operation::Unlink, result) },
                    Request::Reconcile(id, keep) => { let result = reconcile(&root, &keep).map(Response::Reconciled); (id, Operation::Reconcile, result) },
                };
                if results.send((id, operation, result)).is_err() { break; }
            }
        });
        Self { send: Some(send), receive, ready: HashMap::new(), pending: Default::default(), catalog: HashMap::new(), persisted: HashMap::new(), save_errors: HashMap::new(), revision: 0, deferred: HashMap::new(), thread: Some(thread), reconciled: false, reconciling: false, reconcile_failure: None }
    }
}

impl PrivateFiles {
    fn request(&mut self, id: &str, request: Request) -> Result<(), String> {
        self.poll();
        if !valid_id(id) { return Err("Invalid native download archive id".to_string()); }
        if self.send.is_none() { return Err("Native download archive worker closed".to_string()); }
        if !self.pending.contains(id) && !self.ready.contains_key(id) && self.pending.len() + self.ready.len() >= ARCHIVE_CAPACITY { return Err("Native download archive capacity exceeded".to_string()); }
        if self.pending.contains(id) || self.deferred.contains_key(id) {
            let queue = self.deferred.entry(id.to_string()).or_default();
            if matches!(&request, Request::Remove(_) | Request::Unlink(_, _)) { queue.clear(); }
            else if matches!((&request, queue.back()), (Request::Save(_, _, _), Some(Request::Save(_, _, _)))) { queue.pop_back(); }
            else if matches!((&request, queue.back()), (Request::Load(_), Some(Request::Load(_)))) { return Ok(()); }
            if queue.len() >= 4 { return Err("Native download archive per-record queue capacity exceeded".to_string()); }
            queue.push_back(request);
            return Ok(());
        }
        self.ready.remove(id);
        self.send.as_ref().ok_or("Native download archive worker closed")?.try_send(request).map_err(|_| "Native download archive capacity exceeded".to_string())?;
        self.pending.insert(id.to_string());
        Ok(())
    }
    pub fn reconcile(&mut self, keep: std::collections::HashSet<String>) -> Result<bool, String> {
        self.poll();
        if self.reconciled { return Ok(true); }
        if let Some(error) = &self.reconcile_failure { return Err(error.clone()); }
        const KEY: &str = "archive-reconcile";
        if !self.reconciling { self.request(KEY, Request::Reconcile(KEY.to_string(), keep))?; self.reconciling = true; return Ok(false); }
        if self.contains(KEY) { return Ok(false); }
        if let Some(Err(error)) = self.take(KEY) { self.reconciling = false; return Err(error); }
        self.reconciled = true;
        Ok(true)
    }
    pub fn save(&mut self, id: &str, metadata: Value, payload: Vec<u8>) -> Result<u64, String> {
        self.revision += 1;
        let revision = self.revision;
        self.request(id, Request::Save(id.to_string(), revision, Archive { metadata, payload }))?;
        self.save_errors.remove(id);
        Ok(revision)
    }
    pub fn saved(&mut self, id: &str, revision: u64) -> Result<bool, String> {
        self.poll();
        if let Some(error) = self.save_errors.get(id) { return Err(error.clone()); }
        Ok(self.persisted.get(id).is_some_and(|saved| *saved >= revision))
    }
    pub fn summary(&self, id: &str) -> Option<&ArchiveSummary> { self.catalog.get(id) }
    pub fn retain(&mut self, keep: &std::collections::HashSet<String>) {
        let removed = self.catalog.keys().filter(|id| !keep.contains(*id)).cloned().collect::<Vec<_>>();
        for id in removed { if let Err(error) = self.remove(&id) { report_error(&id, &error); } }
    }
    pub fn load(&mut self, id: &str) -> Result<(), String> { self.request(id, Request::Load(id.to_string())) }
    pub fn remove(&mut self, id: &str) -> Result<(), String> {
        self.request(id, Request::Remove(id.to_string()))?;
        self.catalog.remove(id);
        self.reconcile_failure = None;
        Ok(())
    }
    pub fn unlink(&mut self, path: &Path) -> Result<(), String> {
        if !valid_payload(&root(), path) { return Err("Invalid native download payload path".to_string()); }
        let id = format!("payload-{}", path.file_stem().and_then(|name| name.to_str()).ok_or("Invalid native download payload name")?);
        self.request(&id, Request::Unlink(id.clone(), path.to_path_buf()))
    }
    pub fn poll(&mut self) {
        loop {
            match self.receive.try_recv() {
                Ok((id, operation, result)) => {
                    self.pending.remove(&id);
                    match result {
                        Ok(Response::Saved(revision, summary)) => { self.persisted.insert(id.clone(), revision); self.catalog.insert(id.clone(), summary); self.save_errors.remove(&id); },
                        Ok(Response::Loaded(archive, summary)) => { self.catalog.insert(id.clone(), summary); self.ready.insert(id.clone(), Ok(Some(archive))); },
                        Ok(Response::Removed(warning)) => { self.catalog.remove(&id); self.persisted.remove(&id); self.save_errors.remove(&id); if let Some(warning) = warning { report_error(&id, &warning); } },
                        Ok(Response::Unlinked) => {},
                        Ok(Response::Reconciled(report)) => { self.catalog.extend(report.catalog); self.reconciled = true; self.reconciling = false; for (id, error) in report.warnings { report_error(&id, &error); } },
                        Err(error) => {
                            report_error(&id, &error);
                            if !matches!(operation, Operation::Save) { self.catalog.remove(&id); }
                            match operation {
                                Operation::Save => { self.save_errors.insert(id.clone(), error); },
                                Operation::Load => { self.ready.insert(id.clone(), Err(error)); },
                                Operation::Reconcile => { self.reconcile_failure = Some(error); self.reconciling = false; },
                                Operation::Remove => { self.persisted.remove(&id); self.save_errors.remove(&id); },
                                Operation::Unlink => {},
                            }
                        },
                    }
                },
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let error = "Native download archive worker disconnected".to_string();
                    if self.send.is_some() && (!self.pending.is_empty() || !self.deferred.is_empty()) { report_error("", &error); }
                    for id in self.pending.drain() { self.save_errors.insert(id.clone(), error.clone()); self.ready.insert(id, Err(error.clone())); }
                    for (id, _) in self.deferred.drain() { self.save_errors.insert(id.clone(), error.clone()); self.ready.insert(id, Err(error.clone())); }
                    self.send.take();
                    self.catalog.clear();
                    break;
                },
            }
        }
        let ready = self.deferred.keys().filter(|id| !self.pending.contains(*id)).cloned().collect::<Vec<_>>();
        for id in ready {
            let request = self.deferred.get_mut(&id).and_then(VecDeque::pop_front);
            if let Some(request) = request {
                if let Some(send) = &self.send {
                    match send.try_send(request) {
                        Ok(()) => { self.pending.insert(id.clone()); },
                        Err(mpsc::TrySendError::Full(request)) => { self.deferred.entry(id.clone()).or_default().push_front(request); },
                        Err(mpsc::TrySendError::Disconnected(_)) => { let error = "Native download archive worker disconnected".to_string(); report_error(&id, &error); self.save_errors.insert(id.clone(), error.clone()); self.ready.insert(id.clone(), Err(error)); },
                    }
                }
            }
            if self.deferred.get(&id).is_some_and(VecDeque::is_empty) { self.deferred.remove(&id); }
        }
    }
    pub fn take(&mut self, id: &str) -> Option<Result<Option<Archive>, String>> { self.poll(); self.ready.remove(id) }
    pub fn contains(&mut self, id: &str) -> bool { self.poll(); self.pending.contains(id) || self.deferred.contains_key(id) }
    pub fn shutdown(&mut self) {
        while self.send.is_some() && (!self.pending.is_empty() || !self.deferred.is_empty()) { self.poll(); std::thread::sleep(Duration::from_millis(2)); }
        self.send.take();
        if let Some(thread) = self.thread.take() { if thread.join().is_err() { report_error("", "Native download archive worker terminated before shutdown completed"); } }
        self.poll();
    }
}
impl Drop for PrivateFiles { fn drop(&mut self) { self.shutdown(); } }

pub(super) fn report_error(id: &str, error: &str) {
    crate::apps::desktop::src::main::diagnostics::log::warn(&format!("Native download archive: {error}"));
    download_notice(NativeDownloadNotice { tab_id: String::new(), id: (!id.is_empty()).then(|| id.to_string()), filename: String::new(), origin: String::new(), outcome: "archive-failed".to_string(), message: error.to_string(), path: None });
}

fn archive_summary(root: &Path, archive: &Archive) -> ArchiveSummary {
    let payload_present = archive.metadata["payload"].as_str().map(Path::new).filter(|path| valid_payload(root, path)).is_some_and(|path| {
        let expected = archive.metadata["payloadLength"].as_u64();
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink() && expected.is_none_or(|expected| metadata.len() == expected))
    });
    ArchiveSummary { metadata: archive.metadata.clone(), resume_data: !archive.payload.is_empty(), payload_present }
}

pub(super) fn secure_root(root: &Path) -> Result<(), String> {
    std::fs::create_dir_all(root).map_err(|error| error.to_string())?;
    let metadata = std::fs::symlink_metadata(root).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_dir() { return Err("Unsafe native download archive directory".to_string()); }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700)).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn save(root: &Path, id: &str, archive: Archive) -> Result<(), String> {
    if !valid_id(id) || archive.payload.len() > 16 * 1024 * 1024 { return Err("Native download archive limit exceeded".to_string()); }
    secure_root(root)?;
    let metadata = serde_json::to_vec(&archive.metadata).map_err(|error| error.to_string())?;
    if metadata.len() > 128 * 1024 { return Err("Native download archive metadata limit exceeded".to_string()); }
    let temporary = root.join(format!("{id}-{}.tmp", uuid_v4_string()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let mut file = options.open(&temporary).map_err(|error| error.to_string())?;
    let result = (|| {
        file.write_all(&(metadata.len() as u64).to_le_bytes()).map_err(|error| error.to_string())?;
        file.write_all(&metadata).and_then(|_| file.write_all(&archive.payload)).and_then(|_| file.sync_all()).map_err(|error| error.to_string())?;
        drop(file);
        std::fs::rename(&temporary, root.join(format!("{id}.resume"))).map_err(|error| error.to_string())?;
        #[cfg(unix)] std::fs::File::open(root).and_then(|directory| directory.sync_all()).map_err(|error| error.to_string())?;
        Ok(())
    })();
    if let Err(error) = &result {
        if let Err(cleanup) = std::fs::remove_file(&temporary) {
            if cleanup.kind() != std::io::ErrorKind::NotFound { return Err(format!("{error}; native download archive temporary cleanup failed: {cleanup}")); }
        }
    }
    result
}

fn load(root: &Path, id: &str) -> Result<Archive, String> {
    if !valid_id(id) { return Err("Invalid native download archive id".to_string()); }
    let path = root.join(format!("{id}.resume"));
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > 17 * 1024 * 1024 { return Err("Unsafe native download resume archive".to_string()); }
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 { return Err("Native download archive permissions are too broad".to_string()); }
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(target_os = "linux")] { use std::os::unix::fs::OpenOptionsExt; options.custom_flags(libc::O_NOFOLLOW); }
    let mut file = options.open(&path).map_err(|error| error.to_string())?;
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata().map_err(|error| error.to_string())?;
        if opened.dev() != metadata.dev() || opened.ino() != metadata.ino() { return Err("Native download archive changed while opening".to_string()); }
    }
    let mut length = [0u8; 8];
    file.read_exact(&mut length).map_err(|error| error.to_string())?;
    let length = u64::from_le_bytes(length);
    if length > 128 * 1024 || length + 8 > metadata.len() { return Err("Invalid native download archive length".to_string()); }
    let mut bytes = vec![0u8; length as usize];
    file.read_exact(&mut bytes).map_err(|error| error.to_string())?;
    let metadata = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    let mut payload = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut payload).map_err(|error| error.to_string())?;
    if payload.len() > 16 * 1024 * 1024 { return Err("Native download resume payload limit exceeded".to_string()); }
    Ok(Archive { metadata, payload })
}

fn valid_uuid(value: &str) -> bool {
    value.len() == 36 && value.bytes().enumerate().all(|(index, byte)| if matches!(index, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}

pub(super) fn valid_payload(root: &Path, path: &Path) -> bool {
    path.is_absolute() && path.parent() == Some(root) && path.extension().and_then(|extension| extension.to_str()) == Some("payload")
        && path.file_stem().and_then(|name| name.to_str()).is_some_and(valid_uuid)
}

fn unlink_payload(root: &Path, path: &Path) -> Result<(), String> {
    if !valid_payload(root, path) { return Err("Invalid native download payload path".to_string()); }
    let intermediate = path.with_file_name(format!("{}.wkdownload", path.file_name().ok_or("Invalid native download payload name")?.to_string_lossy()));
    for path in [path, intermediate.as_path()] {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => std::fs::remove_file(path).map_err(|error| error.to_string())?,
            Ok(_) => return Err("Unsafe native download payload".to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}

fn remove(root: &Path, id: &str) -> Result<Option<String>, String> {
    if !valid_id(id) { return Err("Invalid native download archive id".to_string()); }
    let path = root.join(format!("{id}.resume"));
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
        Ok(metadata) if !metadata.is_file() || metadata.file_type().is_symlink() => return Err("Unsafe native download archive removal target".to_string()),
        Ok(_) => {},
    }
    let warning = match load(root, id) {
        Ok(archive) => { if let Some(payload) = archive.metadata["payload"].as_str() { unlink_payload(root, Path::new(payload))?; } None },
        Err(error) => Some(format!("Removed unreadable native download archive; orphan payload cleanup will run during the next startup reconciliation: {error}")),
    };
    std::fs::remove_file(&path).map_err(|error| error.to_string())?;
    #[cfg(unix)] std::fs::File::open(root).and_then(|directory| directory.sync_all()).map_err(|error| error.to_string())?;
    Ok(warning)
}

fn reconcile(root: &Path, keep: &std::collections::HashSet<String>) -> Result<ReconcileReport, String> {
    secure_root(root)?;
    let entries = std::fs::read_dir(root).map_err(|error| error.to_string())?.take(4097).collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
    if entries.len() > 4096 { return Err("Native download archive retention capacity exceeded".to_string()); }
    let mut referenced = std::collections::HashSet::new();
    let mut catalog = Vec::new();
    let mut warnings = Vec::new();
    let mut prune_payloads = true;
    for entry in &entries {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("resume") { continue; }
        let Some(id) = path.file_stem().and_then(|name| name.to_str()).filter(|id| valid_id(id)) else { continue; };
        if !keep.contains(id) {
            match remove(root, id) { Ok(Some(warning)) => warnings.push((id.to_string(), warning)), Ok(None) => {}, Err(error) => { prune_payloads = false; warnings.push((id.to_string(), error)); } }
            continue;
        }
        let archive = match load(root, id) { Ok(archive) => archive, Err(error) => { prune_payloads = false; warnings.push((id.to_string(), error)); continue; } };
        if catalog.len() >= ARCHIVE_CAPACITY { return Err("Native download archive catalog capacity exceeded".to_string()); }
        catalog.push((id.to_string(), archive_summary(root, &archive)));
        if let Some(payload) = archive.metadata["payload"].as_str() {
            let payload = PathBuf::from(payload);
            if !valid_payload(root, &payload) { prune_payloads = false; warnings.push((id.to_string(), "Invalid retained native download payload path".to_string())); catalog.pop(); continue; }
            referenced.insert(payload);
        }
    }
    for entry in entries {
        let mut path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("tmp") {
            let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            if name.len() > 37 && name.is_ascii() && name.as_bytes()[name.len() - 37] == b'-' && valid_id(&name[..name.len() - 37]) && valid_uuid(&name[name.len() - 36..]) {
                let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
                if !metadata.is_file() || metadata.file_type().is_symlink() { return Err("Unsafe native download archive temporary file".to_string()); }
                std::fs::remove_file(&path).map_err(|error| error.to_string())?;
            }
            continue;
        }
        if path.extension().and_then(|extension| extension.to_str()) == Some("wkdownload") { path.set_extension(""); }
        if prune_payloads && valid_payload(root, &path) && !referenced.contains(&path) { unlink_payload(root, &path)?; }
    }
    Ok(ReconcileReport { catalog, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Files(PathBuf);
    impl Files {
        fn new() -> Self {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-download-archives").join(uuid_v4_string());
            std::fs::create_dir_all(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }
    }
    impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[core::prelude::v1::test]
    fn archive_roundtrip_rejects_invalid_ids_and_truncated_lengths() {
        let files = Files::new();
        save(&files.0, "record", Archive { metadata: json!({ "platform": "macos", "received": 7 }), payload: vec![4, 2, 1] }).unwrap();
        let restored = load(&files.0, "record").unwrap();
        assert_eq!(restored.metadata["received"], 7);
        assert_eq!(restored.payload, vec![4, 2, 1]);
        for id in ["", "../escape", "record/resume", "record.resume"] { assert!(load(&files.0, id).is_err()); }
        std::fs::write(files.0.join("record.resume"), u64::MAX.to_le_bytes()).unwrap();
        assert!(load(&files.0, "record").is_err());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&files.0).unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[core::prelude::v1::test]
    fn shutdown_drains_the_latest_save_before_a_following_load() {
        let files = Files::new();
        let mut worker = PrivateFiles::new(files.0.clone());
        for version in 0..3 { worker.save("record", json!({ "version": version }), vec![version]).unwrap(); }
        worker.load("record").unwrap();
        worker.shutdown();
        let archive = worker.take("record").unwrap().unwrap().unwrap();
        assert_eq!(archive.metadata["version"], 2);
        assert_eq!(archive.payload, vec![2]);
        assert!(worker.pending.is_empty());
        assert!(worker.deferred.is_empty());
        assert!(worker.thread.is_none());
        assert!(worker.save("record", Value::Null, Vec::new()).is_err());
    }

    #[core::prelude::v1::test]
    fn removing_an_archive_cleans_only_its_direct_private_payload() {
        let files = Files::new();
        let payload = files.0.join(format!("{}.payload", uuid_v4_string()));
        std::fs::write(&payload, b"native bytes").unwrap();
        let intermediate = payload.with_file_name(format!("{}.wkdownload", payload.file_name().unwrap().to_string_lossy()));
        std::fs::write(&intermediate, b"incoming bytes").unwrap();
        save(&files.0, "record", Archive { metadata: json!({ "payload": payload }), payload: Vec::new() }).unwrap();
        remove(&files.0, "record").unwrap();
        assert!(!payload.exists());
        assert!(!intermediate.exists());
        let foreign = files.0.join("foreign.bin");
        std::fs::write(&foreign, b"keep bytes").unwrap();
        save(&files.0, "record", Archive { metadata: json!({ "payload": foreign }), payload: Vec::new() }).unwrap();
        assert!(remove(&files.0, "record").is_err());
        assert_eq!(std::fs::read(&foreign).unwrap(), b"keep bytes");
    }

    #[core::prelude::v1::test]
    fn archive_reconciliation_preserves_referenced_payloads_and_prunes_orphans() {
        let files = Files::new();
        let kept = files.0.join(format!("{}.payload", uuid_v4_string()));
        let orphan = files.0.join(format!("{}.payload", uuid_v4_string()));
        std::fs::write(&kept, b"kept native bytes").unwrap();
        std::fs::write(&orphan, b"old native bytes").unwrap();
        save(&files.0, "keep", Archive { metadata: json!({ "payload": kept }), payload: Vec::new() }).unwrap();
        save(&files.0, "remove", Archive { metadata: Value::Null, payload: vec![1] }).unwrap();
        reconcile(&files.0, &std::collections::HashSet::from(["keep".to_string()])).unwrap();
        assert_eq!(std::fs::read(&kept).unwrap(), b"kept native bytes");
        assert!(!orphan.exists());
        assert!(load(&files.0, "keep").is_ok());
        assert!(load(&files.0, "remove").is_err());
        let abandoned = files.0.join(format!("record-{}.tmp", uuid_v4_string()));
        std::fs::write(&abandoned, b"interrupted archive write").unwrap();
        reconcile(&files.0, &std::collections::HashSet::from(["keep".to_string()])).unwrap();
        assert!(!abandoned.exists());
    }

    #[core::prelude::v1::test]
    fn disconnected_archive_worker_terminates_shutdown_with_an_error() {
        let (send, requests) = mpsc::sync_channel(1);
        let (results, receive) = mpsc::channel();
        drop(requests); drop(results);
        let mut worker = PrivateFiles { send: Some(send), receive, ready: HashMap::new(), pending: std::collections::HashSet::from(["record".to_string()]), catalog: HashMap::new(), persisted: HashMap::new(), save_errors: HashMap::new(), revision: 0, deferred: HashMap::new(), thread: None, reconciled: false, reconciling: false, reconcile_failure: None };
        worker.shutdown();
        assert!(worker.take("record").unwrap().is_err());
        assert!(!worker.contains("record"));
    }
}
