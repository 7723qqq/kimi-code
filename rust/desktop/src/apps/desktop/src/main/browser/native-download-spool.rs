use super::*;
use std::io::{Seek, SeekFrom};
use std::sync::{Condvar, Mutex};
use sha2::{Digest, Sha256};

#[derive(Clone, Default)]
pub(super) struct Status {
    pub ready: bool,
    pub paused: bool,
    pub source_complete: bool,
    pub source_error: Option<String>,
    pub cancelled: bool,
    pub stopped: bool,
    pub published: u64,
    pub terminal: bool,
    pub complete: bool,
    pub error: Option<String>,
    pub identity: Value,
    writing: bool,
}
struct Shared { status: Mutex<Status>, changed: Condvar }
pub(super) struct Spool {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn identity(file: &std::fs::File) -> Result<Value, String> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().map_err(|error| error.to_string())?;
    Ok(json!({ "dev": metadata.dev(), "ino": metadata.ino(), "length": metadata.len() }))
}

fn output(path: &Path, expected: &Value, offset: u64) -> Result<(std::fs::File, Sha256), String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let mut file = match std::fs::symlink_metadata(path) {
        Ok(before) => {
            if !before.is_file() || before.file_type().is_symlink() { return Err("Unsafe browser download target".to_string()); }
            if expected.is_null() { return Err("Browser download target was created before acceptance".to_string()); }
            if let Some(accepted) = expected.get("accepted") {
                let before = super::super::native_file_jobs::value_to_probe(accepted)?;
                let data::FileStatResult::Probe(before) = before else { return Err("Browser download target identity unavailable".to_string()); };
                let current = data::identity_probe(&data::FileCheckShared::default(), &path.to_string_lossy(), &mut data::RealBrowserFileSystem);
                if !data::same_file(&before, Some(&current)) { return Err("Browser download target changed after acceptance".to_string()); }
            }
            let file = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(path).map_err(|error| error.to_string())?;
            let opened = file.metadata().map_err(|error| error.to_string())?;
            if opened.dev() != before.dev() || opened.ino() != before.ino() || expected["dev"].as_f64() != Some(opened.dev() as f64) || expected["ino"].as_f64() != Some(opened.ino() as f64) { return Err("Browser download target identity changed".to_string()); }
            file
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && expected.is_null() && offset == 0 => std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(path).map_err(|error| error.to_string())?,
        Err(error) => return Err(error.to_string()),
    };
    let length = file.metadata().map_err(|error| error.to_string())?.len();
    if length < offset { return Err("Browser download partial length changed".to_string()); }
    let mut digest = Sha256::new();
    if offset > 0 || expected["digest"].is_string() {
        let checkpoint_length = expected["length"].as_u64().unwrap_or(offset);
        if checkpoint_length > length { return Err("Browser download partial length changed".to_string()); }
        let expected = expected["digest"].as_str().ok_or("Browser download partial integrity checkpoint is unavailable")?;
        let mut remaining = checkpoint_length;
        let mut bytes = vec![0u8; 128 * 1024];
        while remaining > 0 {
            let size = remaining.min(bytes.len() as u64) as usize;
            file.read_exact(&mut bytes[..size]).map_err(|error| error.to_string())?;
            digest.update(&bytes[..size]); remaining -= size as u64;
        }
        if format!("{:x}", digest.clone().finalize()) != expected { return Err("Browser download partial contents changed".to_string()); }
        if offset == 0 { digest = Sha256::new(); } else if checkpoint_length != offset { return Err("Browser download integrity checkpoint length changed".to_string()); }
    }
    if length != offset { file.set_len(offset).map_err(|error| error.to_string())?; }
    file.seek(SeekFrom::Start(offset)).map_err(|error| error.to_string())?;
    Ok((file, digest))
}

fn check_output_path(path: &Path, file: &std::fs::File) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let current = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    let opened = file.metadata().map_err(|error| error.to_string())?;
    if current.file_type().is_symlink() || !current.is_file() || current.dev() != opened.dev() || current.ino() != opened.ino() { return Err("Browser download target changed while publishing".to_string()); }
    Ok(())
}

impl Spool {
    pub fn start(source: PathBuf, target: String, offset: u64, source_offset: u64, expected: Value, complete: bool, total: u64, limit: Option<i64>) -> Self {
        let shared = Arc::new(Shared { status: Mutex::new(Status { source_complete: complete, published: offset, ..Default::default() }), changed: Condvar::new() });
        let worker = shared.clone();
        let input = source.clone();
        let thread = std::thread::spawn(move || {
            let result = copy(&worker, &input, Path::new(&target), offset, source_offset, expected, total, limit);
            let mut status = worker.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Err(error) = result { status.error = Some(error); }
            status.writing = false;
            status.terminal = true;
            worker.changed.notify_all();
        });
        Self { shared, thread: Some(thread) }
    }
    pub fn status(&self) -> Status { self.shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone() }
    pub fn pause(&self) -> bool {
        let mut status = self.shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if status.terminal || status.cancelled { return false; }
        status.paused = true;
        self.shared.changed.notify_all();
        while status.writing && !status.terminal { status = self.shared.changed.wait(status).unwrap_or_else(|poisoned| poisoned.into_inner()); }
        !status.terminal && !status.cancelled
    }
    pub fn resume(&self) -> bool {
        let mut status = self.shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if status.terminal || status.cancelled { return false; }
        status.paused = false;
        self.shared.changed.notify_all(); true
    }
    pub fn source_finished(&self, error: Option<String>) {
        let mut status = self.shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        status.source_complete = error.is_none(); status.source_error = error;
        self.shared.changed.notify_all();
    }
    pub fn wake(&self) { self.shared.changed.notify_all(); }
    pub fn stop(&mut self, cancelled: bool) {
        {
            let mut status = self.shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            status.cancelled |= cancelled; status.stopped = true; status.paused = false;
            self.shared.changed.notify_all();
        }
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}
impl Drop for Spool { fn drop(&mut self) { self.stop(false); } }

fn open_input(source: &Path, complete: bool) -> Result<Option<std::fs::File>, std::io::Error> {
    use std::os::unix::fs::OpenOptionsExt;
    let intermediate = source.with_file_name(format!("{}.wkdownload", source.file_name().ok_or_else(|| std::io::Error::other("Invalid native download payload path"))?.to_string_lossy()));
    match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&intermediate) {
        Ok(file) => return Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {},
        Err(error) => return Err(error),
    }
    match std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(source) {
        Ok(file) if complete || file.metadata()?.len() > 0 => Ok(Some(file)),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn copy(shared: &Shared, source: &Path, target: &Path, offset: u64, source_offset: u64, expected: Value, total: u64, limit: Option<i64>) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let root = super::private_files::root();
    super::private_files::secure_root(&root)?;
    if !super::private_files::valid_payload(&root, source) { return Err("Invalid native download spool path".to_string()); }
    let (mut output, mut digest) = output(target, &expected, offset)?;
    let mut output_identity = identity(&output)?;
    output_identity["digest"] = json!(format!("{:x}", digest.clone().finalize()));
    {
        let mut status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        status.ready = true; status.identity = output_identity;
    }
    let mut input: Option<std::fs::File> = None;
    let mut bytes = vec![0u8; 128 * 1024];
    let mut published = offset;
    loop {
        let status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if status.stopped || status.cancelled { drop(status); output.sync_all().map_err(|error| error.to_string())?; return Ok(()); }
        if status.paused {
            let _ = shared.changed.wait_timeout(status, Duration::from_millis(100)).map_err(|_| "Native download pause lock failed")?;
            continue;
        }
        drop(status);
        if input.is_none() {
            let complete = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).source_complete;
            match open_input(source, complete) {
                Ok(Some(mut file)) => {
                    let metadata = file.metadata().map_err(|error| error.to_string())?;
                    if !metadata.is_file() || metadata.nlink() != 1 { return Err("Unsafe native download spool".to_string()); }
                    file.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|error| error.to_string())?;
                    file.seek(SeekFrom::Start(source_offset)).map_err(|error| error.to_string())?;
                    input = Some(file);
                },
                Ok(None) => {
                    let status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    if let Some(error) = &status.source_error { return Err(error.clone()); }
                    if status.source_complete {
                        if !complete { drop(status); continue; }
                        return Err("Native browser download did not create its payload".to_string());
                    }
                    let _ = shared.changed.wait_timeout(status, Duration::from_millis(20));
                    continue;
                },
                Err(error) => return Err(error.to_string()),
            }
        }
        let complete_before_read = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).source_complete;
        let count = input.as_mut().unwrap().read(&mut bytes).map_err(|error| error.to_string())?;
        if count != 0 {
            if limit.is_some_and(|limit| published.saturating_add(count as u64) > limit as u64) { return Err("Agent browser download byte limit exceeded".to_string()); }
            let paused = {
                let mut status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if status.paused || status.stopped { true } else { status.writing = true; false }
            };
            if paused {
                input.as_mut().unwrap().seek(SeekFrom::Current(-(count as i64))).map_err(|error| error.to_string())?;
                continue;
            }
            check_output_path(target, &output)?;
            output.write_all(&bytes[..count]).and_then(|_| output.sync_data()).map_err(|error| error.to_string())?;
            published += count as u64;
            digest.update(&bytes[..count]);
            let mut checkpoint = identity(&output)?;
            checkpoint["digest"] = json!(format!("{:x}", digest.clone().finalize()));
            let mut status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            status.published = published; status.identity = checkpoint; status.writing = false;
            shared.changed.notify_all();
            continue;
        }
        let status = shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(error) = &status.source_error { return Err(error.clone()); }
        if status.source_complete {
            drop(status);
            if !complete_before_read { continue; }
            if total > 0 && published != total { return Err("Native download published length differs from its response".to_string()); }
            output.sync_all().map_err(|error| error.to_string())?;
            check_output_path(target, &output)?;
            shared.status.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).complete = true;
            return Ok(());
        }
        let _ = shared.changed.wait_timeout(status, Duration::from_millis(20));
    }
}

pub(super) fn range_offset(status: u32, content_range: Option<&str>, requested: u64, expected: &str, actual: &str) -> Result<u64, String> {
    if status == 200 || (requested == 0 && status != 206 && (200..300).contains(&status)) { return Ok(0); }
    if status != 206 { return Err(format!("Browser download range response status {status}")); }
    let range = content_range.and_then(|value| value.strip_prefix("bytes ")).and_then(|value| value.split_once('/')).ok_or("Browser download Content-Range missing")?;
    let (start, end) = range.0.split_once('-').ok_or("Invalid browser download Content-Range")?;
    let start = start.parse::<u64>().map_err(|_| "Invalid browser download range start")?;
    let end = end.parse::<u64>().map_err(|_| "Invalid browser download range end")?;
    let length = range.1.parse::<u64>().map_err(|_| "Invalid browser download range length")?;
    if start != requested || end < start || end >= length { return Err("Browser download Content-Range changed".to_string()); }
    if !expected.is_empty() && actual != expected { return Err("Browser download entity validator changed".to_string()); }
    Ok(start)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[core::prelude::v1::test]
    fn resumed_responses_validate_offset_entity_and_full_restart() {
        assert_eq!(range_offset(206, Some("bytes 8-15/16"), 8, "\"entity\"", "\"entity\"").unwrap(), 8);
        assert_eq!(range_offset(200, None, 8, "\"entity\"", "\"new\"").unwrap(), 0);
        assert!(range_offset(206, Some("bytes 7-15/16"), 8, "", "").is_err());
        assert!(range_offset(206, Some("bytes 8-16/16"), 8, "", "").is_err());
        assert!(range_offset(206, Some("bytes 8-15/16"), 8, "\"entity\"", "\"new\"").is_err());
        assert!(range_offset(416, None, 8, "", "").is_err());
        assert!(range_offset(206, Some("bytes 8-15/16"), 0, "", "").is_err());
        assert_eq!(range_offset(206, Some("bytes 0-15/16"), 0, "", "").unwrap(), 0);
    }

    #[core::prelude::v1::test]
    fn output_requires_the_accepted_inode_and_exact_partial_length() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-download-spool").join(uuid_v4_string());
        std::fs::create_dir_all(&root).unwrap();
        struct Files(PathBuf);
        impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let files = Files(root.canonicalize().unwrap());
        let path = files.0.join("target.bin");
        let (mut first, mut digest) = output(&path, &Value::Null, 0).unwrap();
        first.write_all(b"keep").unwrap();
        digest.update(b"keep");
        let mut accepted = identity(&first).unwrap();
        accepted["digest"] = json!(format!("{:x}", digest.finalize()));
        assert!(output(&path, &Value::Null, 0).is_err());
        assert!(output(&path, &accepted, 3).is_err());
        std::fs::write(&path, b"fake").unwrap();
        assert!(output(&path, &accepted, 4).is_err());
        assert!(output(&path, &accepted, 0).is_err());
        std::fs::write(&path, b"keep").unwrap();
        first.write_all(b"uncommitted suffix").unwrap();
        drop(output(&path, &accepted, 4).unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"keep");
        std::fs::rename(&path, files.0.join("original.bin")).unwrap();
        std::fs::write(&path, b"replacement").unwrap();
        assert!(check_output_path(&path, &first).is_err());
        assert!(output(&path, &accepted, 0).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    }

    #[core::prelude::v1::test]
    fn spool_reads_the_native_intermediate_before_its_empty_destination() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-download-intermediate").join(uuid_v4_string());
        std::fs::create_dir_all(&root).unwrap();
        struct Files(PathBuf);
        impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
        let files = Files(root.canonicalize().unwrap());
        let source = files.0.join("download.payload");
        std::fs::write(&source, []).unwrap();
        assert!(open_input(&source, false).unwrap().is_none());
        let intermediate = files.0.join("download.payload.wkdownload");
        std::fs::write(&intermediate, b"native response").unwrap();
        let mut input = open_input(&source, false).unwrap().unwrap();
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"native response");
        drop(input);
        std::fs::rename(&intermediate, &source).unwrap();
        let mut final_input = open_input(&source, true).unwrap().unwrap();
        bytes.clear();
        final_input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"native response");
    }

    #[core::prelude::v1::test]
    fn terminal_spool_cannot_be_restarted_by_resume() {
        let shared = Arc::new(Shared { status: Mutex::new(Status::default()), changed: Condvar::new() });
        let mut spool = Spool { shared, thread: None };
        assert!(spool.pause());
        assert!(spool.status().paused);
        assert!(spool.resume());
        assert!(!spool.status().paused);
        spool.shared.status.lock().unwrap().terminal = true;
        assert!(!spool.pause());
        assert!(!spool.resume());
        spool.stop(true);
        assert!(spool.status().cancelled);
    }
}
