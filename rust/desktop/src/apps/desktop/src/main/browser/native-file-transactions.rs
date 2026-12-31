use crate::prelude::*;
use super::browser_data::{self as data, BrowserFileSystem, FileStatResult};
use super::native_file_jobs::{probe_to_value, value_to_probe};

pub fn transaction_root() -> PathBuf { kimi_home().join("browser").join("file-transactions") }

pub fn is_write(request: &Value) -> bool {
    matches!(request["operation"].as_str(), Some("reserve" | "move" | "access" | "cleanup" | "transaction-ack" | "transaction-recover"))
}

pub fn prepare_request(mut request: Value) -> Value {
    if matches!(request["operation"].as_str(), Some("reserve" | "move" | "access")) {
        request["transactionId"] = json!(uuid_v4_string());
        request["transactionRoot"] = json!(transaction_root());
    }
    request
}

fn text<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value[key].as_str().filter(|value| !value.is_empty() && !value.contains('\0')).ok_or_else(|| format!("Invalid download transaction {key}"))
}

fn absolute(value: &Value, key: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(text(value, key)?);
    if !path.is_absolute() { return Err(format!("Download transaction {key} must be absolute")); }
    Ok(path)
}

fn identity(path: &Path) -> Result<Value, String> {
    let result = data::identity_probe(&data::FileCheckShared::default(), &path.to_string_lossy(), &mut data::RealBrowserFileSystem);
    let FileStatResult::Probe(probe) = &result else { return Err(format!("Download transaction file is unavailable: {}", path.display())); };
    if !probe.stats.isFile() || probe.link.as_ref().is_none_or(|link| link.isSymbolicLink()) { return Err("Unsafe download transaction file".to_string()); }
    Ok(probe_to_value(&result))
}

fn same_object(path: &Path, expected: &Value, content: bool) -> bool {
    let Ok(FileStatResult::Probe(expected)) = value_to_probe(expected) else { return false; };
    let Ok(current) = identity(path) else { return false; };
    let Ok(FileStatResult::Probe(current)) = value_to_probe(&current) else { return false; };
    current.stats.dev == expected.stats.dev && current.stats.ino == expected.stats.ino
        && (!content || (current.stats.size == expected.stats.size && current.stats.mtimeMs == expected.stats.mtimeMs))
}

fn missing(path: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.to_string()),
    }
}

fn sync_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    std::fs::File::open(path).and_then(|file| file.sync_all()).map_err(|error| error.to_string())?;
    Ok(())
}

struct Transaction { path: PathBuf, value: Value, sequence: usize }

impl Transaction {
    fn create(request: &Value) -> Result<Self, String> {
        let id = text(request, "transactionId")?;
        if id.len() != 36 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') { return Err("Invalid download transaction id".to_string()); }
        let root = absolute(request, "transactionRoot")?;
        std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
        let path = root.join(id);
        std::fs::create_dir(&path).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).map_err(|error| error.to_string())?; }
        let mut transaction = Self { path, value: json!({ "request": request, "phase": "registered" }), sequence: 0 };
        transaction.save("registered")?;
        sync_directory(&root)?;
        Ok(transaction)
    }

    fn load(path: PathBuf) -> Result<Self, String> {
        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() { return Err("Unsafe download transaction directory".to_string()); }
        let mut files = std::fs::read_dir(&path).map_err(|error| error.to_string())?.take(1025).collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        if files.len() > 1024 { return Err("Download transaction journal entry limit exceeded".to_string()); }
        files.sort_by_key(|entry| entry.file_name());
        let mut latest = None;
        let mut sequence = 0;
        for entry in files {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") { continue; }
            let Some(index) = name.strip_suffix(".json").and_then(|name| name.parse::<usize>().ok()) else { return Err("Invalid download transaction journal entry".to_string()); };
            sequence = sequence.max(index + 1);
            let metadata = entry.file_type().map_err(|error| error.to_string())?;
            if !metadata.is_file() || metadata.is_symlink() { return Err("Unsafe download transaction journal".to_string()); }
            let mut bytes = Vec::new();
            std::fs::File::open(entry.path()).and_then(|file| file.take(128 * 1024 + 1).read_to_end(&mut bytes)).map_err(|error| error.to_string())?;
            if bytes.len() > 128 * 1024 { return Err("Download transaction journal limit exceeded".to_string()); }
            if let Ok(value) = serde_json::from_slice::<Value>(&bytes) { latest = Some(value); }
        }
        let value = match latest {
            Some(value) => value,
            None if sequence <= 1 => json!({ "request": { "operation": "unregistered" }, "phase": "unregistered" }),
            None => return Err("Download transaction journal is incomplete".to_string()),
        };
        Ok(Self { path, value, sequence })
    }

    fn save(&mut self, phase: &str) -> Result<(), String> {
        self.value["phase"] = json!(phase);
        let path = self.path.join(format!("{:08}.json", self.sequence));
        self.sequence += 1;
        let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(path).map_err(|error| error.to_string())?;
        serde_json::to_writer(&mut file, &self.value).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())?;
        sync_directory(&self.path)
    }

    fn stage(&mut self, directory: &Path) -> Result<PathBuf, String> {
        std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
        let stage = directory.join(format!(".kimi-download-{}", text(&self.value["request"], "transactionId")?));
        self.value["stage"] = json!(stage);
        self.save("staging")?;
        std::fs::create_dir(&stage).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(&stage, std::fs::Permissions::from_mode(0o700)).map_err(|error| error.to_string())?; }
        sync_directory(directory)?;
        Ok(stage)
    }

    fn result(&self) -> Value {
        json!({ "path": self.value["target"], "identity": self.value["payloadIdentity"], "transactionId": self.value["request"]["transactionId"],
            "downloadId": self.value["request"]["downloadId"], "source": self.value["request"]["source"], "downloadPublication": self.value["request"]["downloadPublication"] })
    }

    fn clean_stage(&self) -> Result<(), String> {
        if let Some(stage) = self.value["stage"].as_str() {
            let stage = Path::new(stage);
            if !missing(stage)? {
                let metadata = std::fs::symlink_metadata(stage).map_err(|error| error.to_string())?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() { return Err("Download transaction staging directory changed".to_string()); }
                for name in ["payload", "backup"] {
                    let path = stage.join(name);
                    if !missing(&path)? {
                        let metadata = std::fs::symlink_metadata(&path).map_err(|error| error.to_string())?;
                        if !metadata.is_file() || metadata.file_type().is_symlink() { return Err("Unsafe download transaction staging entry".to_string()); }
                        let expected = if name == "backup" { &self.value["targetIdentity"] } else { &self.value["payloadIdentity"] };
                        if !expected.is_null() && !same_object(&path, expected, name == "backup") { return Err("Download transaction staging entry changed; journal retained".to_string()); }
                        std::fs::remove_file(&path).map_err(|error| error.to_string())?;
                    }
                }
                std::fs::remove_dir(stage).map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<(), String> {
        self.clean_stage()?;
        let mut entries = std::fs::read_dir(&self.path).map_err(|error| error.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|error| error.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let metadata = entry.file_type().map_err(|error| error.to_string())?;
            if !metadata.is_file() || metadata.is_symlink() || !entry.file_name().to_string_lossy().ends_with(".json") { return Err("Unexpected download transaction entry".to_string()); }
            std::fs::remove_file(entry.path()).map_err(|error| error.to_string())?;
        }
        std::fs::remove_dir(&self.path).map_err(|error| error.to_string())
    }
}

fn publish_new(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        unsafe { windows::Win32::Storage::FileSystem::MoveFileW(&HSTRING::from(source.to_string_lossy().as_ref()), &HSTRING::from(target.to_string_lossy().as_ref())) }
            .map_err(|error| std::io::Error::from_raw_os_error(error.code().0 & 0xffff))
    }
    #[cfg(not(windows))]
    {
        std::fs::hard_link(source, target)?;
        std::fs::remove_file(source)
    }
}

pub fn execute(request: &Value) -> Result<Value, String> {
    match execute_with(request, &|_| Ok(())) {
        Ok(value) => Ok(value),
        Err(error) => match recover_one(request) {
            Ok(value) if !value.is_null() => Ok(value),
            Ok(_) => Err(error),
            Err(recovery) => Err(format!("{error}; download transaction recovery retained its journal: {recovery}")),
        },
    }
}

fn execute_with(request: &Value, checkpoint: &dyn Fn(&str) -> Result<(), String>) -> Result<Value, String> {
    let operation = text(request, "operation")?;
    if operation == "move" {
        if let Some(expected) = request.get("expectedTarget") {
            let target = absolute(request, "target")?;
            let accepted = if expected.is_null() { missing(&target)? } else { same_object(&target, expected, true) };
            if !accepted { return Err("Download target changed before publication".to_string()); }
        }
    }
    let mut transaction = Transaction::create(request)?;
    let directory = if operation == "move" { absolute(request, "target")?.parent().ok_or("Download target has no parent")?.to_path_buf() } else { absolute(request, "directory")? };
    let stage = transaction.stage(&directory)?;
    let payload = stage.join("payload");
    if operation == "move" {
        let source = absolute(request, "source")?;
        let target = absolute(request, "target")?;
        if source == target { return Err("Download move paths are identical".to_string()); }
        transaction.value["sourceIdentity"] = identity(&source)?;
        transaction.value["target"] = json!(target);
        if let Some(expected) = request.get("expectedTarget") {
            let accepted = if expected.is_null() { missing(&target)? } else { same_object(&target, expected, true) };
            if !accepted { return Err("Download target changed before publication".to_string()); }
        }
        if !missing(&target)? { transaction.value["targetIdentity"] = identity(&target)?; }
        transaction.save("copying")?;
        let mut input = std::fs::File::open(&source).map_err(|error| error.to_string())?;
        let mut output = std::fs::OpenOptions::new().create_new(true).write(true).open(&payload).map_err(|error| error.to_string())?;
        checkpoint("payload-created")?;
        std::io::copy(&mut input, &mut output).map_err(|error| error.to_string())?;
        output.sync_all().map_err(|error| error.to_string())?;
        drop(output);
        if !same_object(&source, &transaction.value["sourceIdentity"], true) { return Err("Download source changed while moving".to_string()); }
        transaction.value["payloadIdentity"] = identity(&payload)?;
        transaction.save("installing")?;
        if !transaction.value["targetIdentity"].is_null() {
            if !same_object(&target, &transaction.value["targetIdentity"], true) { return Err("Download target changed while moving".to_string()); }
            publish_new(&target, &stage.join("backup")).map_err(|error| error.to_string())?;
        } else if !missing(&target)? { return Err("Download target was created while moving".to_string()); }
        checkpoint("target-backed-up")?;
        publish_new(&payload, &target).map_err(|error| error.to_string())?;
        sync_directory(&directory)?;
        transaction.save("installed")?;
        checkpoint("target-installed")?;
        checkpoint("before-source-remove")?;
        if !same_object(&source, &transaction.value["sourceIdentity"], true) { return Err("Download source changed before commit".to_string()); }
        std::fs::remove_file(&source).map_err(|error| error.to_string())?;
        sync_directory(source.parent().ok_or("Download source has no parent")?)?;
        checkpoint("source-removed")?;
        transaction.save("committed")?;
        checkpoint("committed")?;
        Ok(transaction.result())
    } else {
        let output = std::fs::OpenOptions::new().write(true).create_new(true).open(&payload).map_err(|error| error.to_string())?;
        output.sync_all().map_err(|error| error.to_string())?;
        drop(output);
        checkpoint("payload-created")?;
        transaction.value["payloadIdentity"] = identity(&payload)?;
        transaction.save("reserved")?;
        if operation == "access" {
            transaction.finish()?;
            return Ok(json!("granted"));
        }
        let filename = text(request, "filename")?.rsplit(['/', '\\']).next().filter(|name| !name.is_empty() && *name != "." && *name != "..").unwrap_or("download");
        let (stem, extension) = filename.rfind('.').filter(|index| *index > 0).map(|index| (&filename[..index], &filename[index..])).unwrap_or((filename, ""));
        for index in 0..256 {
            let target = directory.join(if index == 0 { filename.to_string() } else { format!("{stem} ({index}){extension}") });
            transaction.value["target"] = json!(target);
            transaction.save("publishing")?;
            #[cfg(windows)]
            let published = publish_new(&payload, &target);
            #[cfg(not(windows))]
            let published = std::fs::hard_link(&payload, &target);
            match published {
                Ok(()) => {
                    sync_directory(&directory)?;
                    checkpoint("reservation-published")?;
                    transaction.value["payloadIdentity"] = identity(&target)?;
                    transaction.save("ready")?;
                    return Ok(transaction.result());
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {},
                Err(error) => return Err(error.to_string()),
            }
        }
        Err("Download reservation name limit exceeded".to_string())
    }
}

fn reconcile(mut transaction: Transaction) -> Result<Value, String> {
    let operation = text(&transaction.value["request"], "operation")?.to_string();
    if operation == "move" && transaction.value.get("target").is_some() {
        let source = absolute(&transaction.value["request"], "source")?;
        let target = absolute(&transaction.value, "target")?;
        let committed = transaction.value["phase"] == "committed" || missing(&source)? || (!transaction.value["sourceIdentity"].is_null() && !same_object(&source, &transaction.value["sourceIdentity"], false));
        if committed {
            if !same_object(&target, &transaction.value["payloadIdentity"], true) { return Err("Committed download move target changed; reconciliation retained".to_string()); }
            if transaction.value["phase"] != "committed" { transaction.save("committed")?; }
            return Ok(transaction.result());
        }
        if !transaction.value["payloadIdentity"].is_null() && same_object(&target, &transaction.value["payloadIdentity"], true) {
            std::fs::remove_file(&target).map_err(|error| error.to_string())?;
        }
        if let Some(stage) = transaction.value["stage"].as_str() {
            let backup = Path::new(stage).join("backup");
            if !missing(&backup)? {
                if !same_object(&backup, &transaction.value["targetIdentity"], true) { return Err("Download move rollback backup changed; reconciliation retained".to_string()); }
                if same_object(&target, &transaction.value["targetIdentity"], true) {
                    std::fs::remove_file(&backup).map_err(|error| error.to_string())?;
                } else {
                    if !missing(&target)? { return Err("Download move rollback target changed; reconciliation retained".to_string()); }
                    publish_new(&backup, &target).map_err(|error| error.to_string())?;
                }
            }
        }
    } else if let Some(target) = transaction.value["target"].as_str() {
        let target = Path::new(target);
        if same_object(target, &transaction.value["payloadIdentity"], false) && std::fs::metadata(target).is_ok_and(|metadata| metadata.len() == 0) {
            std::fs::remove_file(target).map_err(|error| error.to_string())?;
        }
    }
    transaction.finish()?;
    Ok(Value::Null)
}

pub fn recover_one(request: &Value) -> Result<Value, String> {
    let root = absolute(request, "transactionRoot")?;
    let id = text(request, "transactionId")?;
    if id.len() != 36 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') { return Err("Invalid download transaction id".to_string()); }
    let path = root.join(id);
    if missing(&path)? { return Ok(Value::Null); }
    let transaction = Transaction::load(path)?;
    if transaction.value["phase"] == "acknowledged" { transaction.finish().map(|_| Value::Null) } else { reconcile(transaction) }
}

pub fn acknowledge(request: &Value) -> Result<Value, String> {
    let root = absolute(request, "transactionRoot")?;
    let id = text(request, "transactionId")?;
    if id.len() != 36 || !id.bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-') { return Err("Invalid download transaction id".to_string()); }
    let path = root.join(id);
    if missing(&path)? { return Ok(Value::Null); }
    let mut transaction = Transaction::load(path)?;
    transaction.save("acknowledged")?;
    transaction.finish()?;
    Ok(Value::Null)
}

pub fn recover_all(root: &Path) -> Result<Value, String> {
    if missing(root)? { return Ok(json!({ "committed": [], "errors": [], "more": false })); }
    let mut committed = Vec::new();
    let mut errors = Vec::new();
    let mut count = 0;
    let mut bytes = 0;
    let mut more = false;
    for entry in std::fs::read_dir(root).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        count += 1;
        if count > 256 { more = true; break; }
        let (value, failed) = match Transaction::load(entry.path()).and_then(|transaction| {
            if transaction.value["phase"] == "acknowledged" { transaction.finish().map(|_| Value::Null) } else { reconcile(transaction) }
        }) {
            Ok(value) => (value, false),
            Err(error) => (json!({ "transactionId": entry.file_name().to_string_lossy(), "error": error.chars().take(4096).collect::<String>() }), true),
        };
        if value.is_null() { continue; }
        let size = serde_json::to_vec(&value).map_err(|error| error.to_string())?.len();
        if size > 96 * 1024 { return Err("Download transaction recovery result exceeds the worker limit".to_string()); }
        if bytes + size > 96 * 1024 { more = true; break; }
        bytes += size;
        if failed { errors.push(value); } else { committed.push(value); }
    }
    Ok(json!({ "committed": committed, "errors": errors, "more": more }))
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Files(PathBuf);
    impl Files {
        fn new() -> Self {
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.tmp/native-browser-transactions").join(uuid_v4_string());
            std::fs::create_dir_all(&root).unwrap();
            Self(root.canonicalize().unwrap())
        }
        fn request(&self, operation: &str) -> Value {
            json!({ "operation": operation, "transactionId": uuid_v4_string(), "transactionRoot": self.0.join("journals"), "directory": self.0,
                "filename": "reserved.bin", "source": self.0.join("source.bin"), "target": self.0.join("target.bin"), "downloadId": "persisted-id" })
        }
    }
    impl Drop for Files { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    #[core::prelude::v1::test]
    fn reservation_recovery_cleans_every_unacknowledged_creation_boundary() {
        for stage in ["payload-created", "reservation-published"] {
            let files = Files::new();
            let request = files.request("reserve");
            assert!(execute_with(&request, &|at| if at == stage { Err("simulated worker termination".to_string()) } else { Ok(()) }).is_err());
            assert!(recover_one(&request).unwrap().is_null());
            assert!(!files.0.join("reserved.bin").exists());
            assert_eq!(std::fs::read_dir(files.0.join("journals")).unwrap().count(), 0);
        }
    }

    #[core::prelude::v1::test]
    fn move_recovery_rolls_back_before_source_removal_and_replays_commit_after_it() {
        for stage in ["payload-created", "target-backed-up", "target-installed", "before-source-remove", "source-removed", "committed"] {
            let files = Files::new();
            let request = files.request("move");
            let source = files.0.join("source.bin");
            let target = files.0.join("target.bin");
            std::fs::write(&source, b"download bytes").unwrap();
            std::fs::write(&target, b"original target").unwrap();
            assert!(execute_with(&request, &|at| if at == stage { Err("simulated worker termination".to_string()) } else { Ok(()) }).is_err());
            let recovered = recover_one(&request).unwrap();
            if matches!(stage, "source-removed" | "committed") {
                assert_eq!(recovered["downloadId"], "persisted-id");
                assert_eq!(std::fs::read(&target).unwrap(), b"download bytes");
                assert!(!source.exists());
                assert_eq!(recover_one(&request).unwrap()["path"], recovered["path"]);
                acknowledge(&request).unwrap();
            } else {
                assert!(recovered.is_null());
                assert_eq!(std::fs::read(&source).unwrap(), b"download bytes");
                assert_eq!(std::fs::read(&target).unwrap(), b"original target");
            }
            assert_eq!(std::fs::read_dir(files.0.join("journals")).unwrap().count(), 0);
        }
    }

    #[core::prelude::v1::test]
    fn committed_move_replay_preserves_a_recreated_source_path() {
        let files = Files::new();
        let request = files.request("move");
        let source = files.0.join("source.bin");
        let target = files.0.join("target.bin");
        std::fs::write(&source, b"download bytes").unwrap();
        assert!(execute_with(&request, &|stage| {
            if stage == "source-removed" {
                std::fs::write(&source, b"new unrelated source").unwrap();
                return Err("simulated worker termination".to_string());
            }
            Ok(())
        }).is_err());
        let committed = recover_one(&request).unwrap();
        assert_eq!(committed["downloadId"], "persisted-id");
        assert_eq!(committed["path"], json!(target));
        assert_eq!(std::fs::read(&source).unwrap(), b"new unrelated source");
        assert_eq!(std::fs::read(&target).unwrap(), b"download bytes");
        acknowledge(&request).unwrap();
    }

    #[core::prelude::v1::test]
    fn rollback_preserves_changed_targets_and_the_original_backup() {
        let files = Files::new();
        let request = files.request("move");
        let source = files.0.join("source.bin");
        let target = files.0.join("target.bin");
        std::fs::write(&source, b"download bytes").unwrap();
        std::fs::write(&target, b"original target").unwrap();
        assert!(execute_with(&request, &|stage| {
            if stage == "target-installed" {
                std::fs::write(&target, b"new unrelated target contents").unwrap();
                return Err("simulated worker termination".to_string());
            }
            Ok(())
        }).is_err());
        assert!(recover_one(&request).is_err());
        let stage = files.0.join(format!(".kimi-download-{}", request["transactionId"].as_str().unwrap()));
        assert_eq!(std::fs::read(stage.join("backup")).unwrap(), b"original target");
        assert_eq!(std::fs::read(&source).unwrap(), b"download bytes");
        assert_eq!(std::fs::read(&target).unwrap(), b"new unrelated target contents");
        assert_eq!(std::fs::read_dir(files.0.join("journals")).unwrap().count(), 1);
    }

    #[core::prelude::v1::test]
    fn recovery_cleans_partial_registration_and_acknowledgement_journals() {
        let files = Files::new();
        let unregistered = files.request("reserve");
        let path = files.0.join("journals").join(unregistered["transactionId"].as_str().unwrap());
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("00000000.json"), b"{\"phase\":").unwrap();
        assert!(recover_one(&unregistered).unwrap().is_null());
        assert!(!path.exists());
        let request = files.request("move");
        std::fs::write(files.0.join("source.bin"), b"download bytes").unwrap();
        std::fs::write(files.0.join("target.bin"), b"original target").unwrap();
        execute(&request).unwrap();
        let path = files.0.join("journals").join(request["transactionId"].as_str().unwrap());
        let mut transaction = Transaction::load(path.clone()).unwrap();
        transaction.save("acknowledged").unwrap();
        std::fs::remove_file(path.join("00000000.json")).unwrap();
        assert!(recover_one(&request).unwrap().is_null());
        assert!(!path.exists());
        assert_eq!(std::fs::read(files.0.join("target.bin")).unwrap(), b"download bytes");
    }

    #[core::prelude::v1::test]
    fn publication_rejects_a_target_created_or_changed_after_acceptance() {
        for existing in [false, true] {
            let files = Files::new();
            let source = files.0.join("source.bin");
            let target = files.0.join("target.bin");
            std::fs::write(&source, b"download bytes").unwrap();
            if existing { std::fs::write(&target, b"accepted").unwrap(); }
            let mut request = files.request("move");
            request["expectedTarget"] = if existing { identity(&target).unwrap() } else { Value::Null };
            std::fs::write(&target, b"changed target bytes").unwrap();
            assert!(execute(&request).is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"changed target bytes");
            assert_eq!(std::fs::read(&source).unwrap(), b"download bytes");
            recover_one(&request).unwrap();
        }
        let files = Files::new();
        std::fs::write(files.0.join("source.bin"), b"download bytes").unwrap();
        let mut request = files.request("move");
        request["expectedTarget"] = Value::Null;
        let published = execute(&request).unwrap();
        assert_eq!(std::fs::read(files.0.join("target.bin")).unwrap(), b"download bytes");
        assert_eq!(published["path"], request["target"]);
        acknowledge(&request).unwrap();
    }

    #[core::prelude::v1::test]
    fn reservation_recovery_preserves_downloaded_bytes_and_replaced_files() {
        for replaced in [false, true] {
            let files = Files::new();
            let request = files.request("reserve");
            let result = execute(&request).unwrap();
            let target = PathBuf::from(result["path"].as_str().unwrap());
            if replaced { std::fs::remove_file(&target).unwrap(); }
            std::fs::write(&target, b"keep bytes").unwrap();
            recover_one(&request).unwrap();
            assert_eq!(std::fs::read(target).unwrap(), b"keep bytes");
        }
    }
}
