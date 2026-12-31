use super::*;

pub const SHA: &str = "0123456789abcdef0123456789abcdef01234567";

pub struct Fixture(pub PathBuf);
impl Fixture {
    pub fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.tmp");
        fs::create_dir_all(&root).unwrap();
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let name: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
        let path = root.join(format!("npp-{name}"));
        fs::create_dir(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}
impl Drop for Fixture { fn drop(&mut self) { fs::remove_dir_all(&self.0).unwrap(); } }

pub fn executable(target: &str) -> Vec<u8> {
    let mut bytes = vec![0; 256];
    match target {
        "win32-x64" => {
            bytes[..2].copy_from_slice(b"MZ");
            bytes[60..64].copy_from_slice(&128_u32.to_le_bytes());
            bytes[128..134].copy_from_slice(b"PE\0\0\x64\x86");
        }
        "linux-x64" => {
            bytes[..6].copy_from_slice(b"\x7fELF\x02\x01");
            bytes[18..20].copy_from_slice(&62_u16.to_le_bytes());
        }
        _ => {
            bytes[..4].copy_from_slice(&0xfeedfacf_u32.to_le_bytes());
            bytes[4..8].copy_from_slice(&(if target == "darwin-arm64" {0x0100000c_u32} else {0x01000007_u32}).to_le_bytes());
        }
    }
    bytes
}

pub fn write_bundle(root: &Path, target: &str, sha: &str, actual_executable: Option<&Path>) -> (Value, String) {
    fs::create_dir_all(root.join("backend")).unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::create_dir_all(root.join("web")).unwrap();
    let suffix = if target.starts_with("win32") {".exe"} else {""};
    let frontend = format!("kimi-desktop{suffix}");
    let backend = format!("backend/kimi-desktop-backend{suffix}");
    let mut files = Vec::new();
    let mut entries = vec![(frontend.as_str(),true),(backend.as_str(),true),("assets/index.html",false),("web/index.html",false)];
    if target.starts_with("darwin-") { entries.push(("native/clamshell-tool/clamshell-tool",true)); }
    for (name, executable_file) in entries {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        if executable_file {
            if let Some(actual) = actual_executable { fs::copy(actual,&path).unwrap(); }
            else { fs::write(&path,executable(target)).unwrap(); }
        } else { fs::write(&path,b"native-preview-resource").unwrap(); }
        files.push(json!({"path":name,"sha256":sha256_file(&path).unwrap(),"size":fs::metadata(&path).unwrap().len(),"executable":executable_file}));
    }
    let manifest = json!({"schemaVersion":1,"runtime":"gpui","launcherProtocol":1,"repo":NATIVE_REPOSITORY,"headRepo":NATIVE_REPOSITORY,
        "pr":42,"commitSha":sha,"branch":"feat/native","title":"Native fixture","builtAt":"2026-01-01T00:00:00.000Z","desktopVersion":"0.1.0",
        "target":target,"frontend":frontend,"backend":backend,"resources":"assets","webAssets":"web","files":files});
    fs::write(root.join(NATIVE_MANIFEST),serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
    let hash = sha256_file(&root.join(NATIVE_MANIFEST)).unwrap();
    (manifest,hash)
}

pub fn active(sha: &str) -> Value {
    json!({"pr":42,"commitSha":sha,"shortSha":sha.chars().take(7).collect::<String>(),"branch":"feat/native","title":"Native fixture","author":null,
        "builtAt":"2026-01-01T00:00:00.000Z","activatedAt":"2026-01-01T00:00:00.000Z","nativeIncluded":true,"nativeFallback":false})
}

pub fn selected_state(target: &str, sha: &str, hash: &str) -> Value {
    json!({"schemaVersion":1,"active":active(sha),"native":{"target":target,"manifestSha256":hash},"bootFailures":0,"lastRollback":null})
}
